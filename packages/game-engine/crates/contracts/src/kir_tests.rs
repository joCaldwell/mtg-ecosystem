//! KIR signatures, operand scope, and executor qualification.
use mtg_contracts::kir::*;
use mtg_contracts::{FunctioningZone as FZ, *};
use std::collections::BTreeSet;

const SUBS: &str = r#"
$FIND|{"do":{"verb":"search","player":$YS,"search":{"filter":[{"atom":"type","kind":"land"},{"atom":"basic"}],"maximum":{"amount":"fixed","value":"1"},"to":{"to":"battlefield","controller":$YS,"tapped":true}}}}
$YS|{"player":"is","who":{"ref":"controller","role":"spell_controller"}}
$YT|{"player":"is","who":{"ref":"controller","role":"ability_controller"}}
$OS|{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}
$OT|{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}}
$BC|{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}
$C|[{"atom":"type","kind":"creature"}]
$SRC|{"set":"one","object":{"ref":"source"}}
$T0|{"set":"one","object":{"ref":"target","slot":0}}
$G1S|{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"1"}}}
$GERM|{"token":"recipe","kind":"creature","colors":[],"subtypes":["Germ"],"power":{"amount":"fixed","value":"0"},"toughness":{"amount":"fixed","value":"0"}}
$G1T|{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"amount":{"amount":"fixed","value":"1"}}}
"#;
fn k<T: serde::de::DeserializeOwned>(s: &str) -> T {
    let mut out = s.to_owned();
    for (a, b) in lines(SUBS).map(|l| l.split_once('|').unwrap()) {
        out = out.replace(a, b);
    }
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("bad json {out}: {e}"))
}
fn lines(s: &str) -> impl Iterator<Item = &str> {
    s.lines().map(str::trim).filter(|l| !l.is_empty())
}
fn spell(targets: &[TargetSpec]) -> Env<'_> {
    Env {
        in_combat: false,
        cast_options: &[],
        linked_type: false,
        aura: false,
        granted: false,
        context: Context::Spell,
        source_zone: FZ::Stack,
        targets,
        event: None,
        announced_x: false,
        divided: false,
        single_cost_object: false,
        exiles_graveyard_source: false,
        chosen_counter_removal: false,
    }
}
fn trig<'a>(targets: &'a [TargetSpec], event: Option<&'a EventPattern>) -> Env<'a> {
    let mut e = spell(targets);
    (e.context, e.source_zone, e.event) = (Context::Triggered, FZ::Battlefield, event);
    e
}
fn target(dom: TargetDomain, cr: bool) -> Vec<TargetSpec> {
    let t = TargetSpec::new(0, "line:0:1", dom);
    vec![if cr {
        t.with_filter(PermanentFilter::any().with_types([CardKind::Creature]))
    } else {
        t
    }]
}
fn run_table(block: &str, env: &Env<'_>) {
    for (want, raw) in lines(block).map(|l| l.split_once('|').unwrap()) {
        let res = check(&k(raw), env);
        match want {
            "ok" => assert!(res.is_ok(), "{raw}: {res:?}"),
            "ex" => assert_eq!(res.unwrap().tiers, Tiers::EXECUTES, "{raw}"),
            "scope" => assert!(matches!(res, Err(KirError::Scope(_))), "{raw}: {res:?}"),
            "type" => assert!(matches!(res, Err(KirError::Type(_))), "{raw}: {res:?}"),
            "ua" => assert!(matches!(res, Err(KirError::Unaudited(_))), "{raw}: {res:?}"),
            "hid" => assert_eq!(res, Err(KirError::HiddenCount), "{raw}"),
            msg => assert_eq!(res, Err(KirError::Unaudited(msg.into())), "{raw}"),
        }
    }
}

#[test]
fn event_patterns_scope_control_zones_and_votes() {
    let pair = |a, b| EventPattern::AnyOf {
        first: Box::new(a),
        second: Box::new(b),
    };
    let entry = EventPattern::self_enters();
    let atk: EventPattern =
        k(r#"{"event":"attacks","attacker":[{"atom":"is","object":{"ref":"source"}}]}"#);
    let death: EventPattern = k(r#"{"event":"dies","object":$C}"#);
    let valid = pair(atk, pair(entry.clone(), death));
    check_event(&valid, false, false).unwrap();
    assert!(valid.supplies_player(EventPlayerRole::ControllerOfEventObject));
    let pl: EventPattern = k(
        r#"{"event":"counters_placed","object":[],"counter":{"counter":"loyalty"},"placer":$YT,"per_counter":false}"#,
    );
    let mix = pair(pl.clone(), entry);
    check_event(&mix, false, false).unwrap();
    for l in lines(
        r#"
ok|0|{"event":"cast","caster":$YT,"spell":[],"not_from":"own_hand"}
ok|0|{"event":"becomes_tapped","object":[{"atom":"is","object":{"ref":"source"}}]}
ok|1|{"event":"dies","object":[{"atom":"is","object":{"ref":"attached_to"}},{"atom":"type","kind":"creature"}]}
err|0|{"event":"any_of","first":{"event":"grouped","by":"event","pattern":{"event":"enters","object":$C}},"second":{"event":"enters","object":[]}}
err|0|{"event":"any_of","first":{"event":"enters","object":[{"atom":"is","object":{"ref":"source"}}]},"second":{"event":"enters","object":[{"atom":"is","object":{"ref":"attached_to"}}]}}
err|0|{"event":"any_of","first":{"event":"enters","object":[{"atom":"is","object":{"ref":"source"}}]},"second":{"event":"cast","caster":$YT,"spell":[{"atom":"is","object":{"ref":"source"}}]}}
err|0|{"event":"cast","caster":$YT,"spell":[],"from":"own_graveyard","not_from":"own_hand"}
err|0|{"event":"becomes_tapped","object":$C,"activator":{"player":"each_player"},"untapped":true}
err|0|{"event":"cast","caster":{"player":"each_player"},"spell":[{"atom":"tapped"}]}
err|0|{"event":"attacks","attacker":[{"atom":"any_of","alternatives":[[{"atom":"untapped"}]]}]}
err|1|{"event":"dies","object":[{"atom":"type","kind":"creature"},{"atom":"is_not","object":{"ref":"attached_to"}}]}
err|1|{"event":"becomes_tapped","object":[],"payment":{"keyword":"crew","source":[{"atom":"any_of","alternatives":[[{"atom":"is_not","object":{"ref":"attached_to"}}],$C]}]}}
"#,
    ) {
        let s: Vec<_> = l.splitn(3, '|').collect();
        assert_eq!(
            check_event(&k(s[2]), s[1] == "1", false).is_ok(),
            s[0] == "ok",
            "{l}"
        );
    }

    let (e, mut ex) = (spell(&[]), spell(&[]));
    ex.announced_x = true;
    let tgain: Node = k(
        r#"{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"target","slot":0}},"amount":{"amount":"fixed","value":"2"}}}"#,
    );
    let (pt, ct) = (
        target(TargetDomain::AnyPlayer, false),
        target(TargetDomain::BattlefieldPermanent, true),
    );
    assert!(
        matches!(check(&tgain, &e), Err(KirError::Scope(_)))
            && matches!(check(&tgain, &spell(&ct)), Err(KirError::Type(_)))
    );
    run_table(
        r#"
ok|{"for_each":{"var":7,"over":{"over":"players","players":$OS},"body":{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"bound_var","id":7}},"amount":{"amount":"fixed","value":"1"}}}}}
ok|{"seq":[{"keep":{"id":0,"node":$G1S}},{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"var","of":{"ref":"past","of":{"past":"kept","id":0},"role":"amount"}}}}]}
scope|{"do":{"verb":"gain_life","player":{"player":"is","who":{"ref":"bound_var","id":7}},"amount":{"amount":"fixed","value":"1"}}}
scope|{"seq":[{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"var","of":{"ref":"past","of":{"past":"kept","id":0},"role":"amount"}}}},{"keep":{"id":0,"node":$G1S}}]}
ok|{"choose":{"var":0,"chooser":{"by":"decision","player":$YS},"domain":{"domain":"objects","set":$BC,"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":$G1S}}
ok|{"do":{"verb":"game_result","player":$OS,"result":"loses"}}
type|{"choose":{"var":0,"chooser":{"by":"decision","player":$YS},"domain":{"domain":"objects","set":$BC,"minimum":{"amount":"fixed","value":"2"},"maximum":{"amount":"fixed","value":"1"}},"body":$G1S}}
type|{"unless_pays":{"payer":$YS,"payment":{"term":"pay_life","amount":{"amount":"fixed","value":"-1"}},"node":$G1S}}
type|{"do":{"verb":"game_result","player":$OS,"result":"wins"}}
ua|{"for_each":{"var":0,"over":{"over":"objects","set":{"set":"matching","zone":{"zone":"exile"},"filter":[]}},"body":$G1S}}
ua|{"optional":{"chooser":$OS,"node":$G1S}}
ua|{"if":{"condition":{"cond":"exists","set":$SRC},"then":$G1S,"otherwise":{"do":{"verb":"shuffle","player":$YS}}}}
ua|{"seq":[{"do":{"verb":"gain_life","player":{"player":"controller_of","object":{"ref":"source"}},"amount":{"amount":"fixed","value":"1"}}}]}
ua|{"choose":{"var":0,"chooser":{"by":"decision","player":$YS},"domain":{"domain":"objects","set":$BC,"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"2"}},"body":$G1S}}
hid|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"hand","of":$YS},"filter":$C}}}}
hid|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"library","of":$YS},"filter":$C}}}}
ex|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"hand","of":$YS},"filter":[]}}}}
ex|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":$BC}}}
ex|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"graveyards"},"filter":$C}}}}
ua|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"library","of":$YS},"filter":[]}}}}
ua|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"matching","zone":{"zone":"exile"},"filter":$C}}}}
ok|{"do":{"verb":"move","what":$BC,"to":{"to":"exile"}}}
ex|{"do":{"verb":"destroy","what":$BC,"regeneration_forbidden":true}}
ok|{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"controlled_by","player":$YS}]}}}
ua|{"do":{"verb":"move","what":$BC,"to":{"to":"owner_library_top"}}}
ua|{"do":{"verb":"move","what":{"set":"matching","zone":{"zone":"graveyards"},"filter":[{"atom":"tapped"}]},"to":{"to":"exile"}}}
ua|{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"blocking"}]}}}
ua|{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"controlled_by","player":{"player":"each_player"}}]}}}
scope|{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"mana_value","cmp":"at_most","value":{"amount":"var","of":{"ref":"announced_x"}}}]}}}
scope|{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"controlled_by","player":$YT}]}}}
ex|{"seq":[{"keep":{"id":0,"node":$FIND}},{"do":{"verb":"untap","what":{"set":"past","of":{"past":"kept","id":0},"reached":{"zone":"battlefield"}}}}]}
ua|{"seq":[{"keep":{"id":0,"node":$FIND}},{"do":{"verb":"phase_out","what":{"set":"past","of":{"past":"kept","id":0},"reached":{"zone":"battlefield"}}}}]}
ua|{"seq":[{"keep":{"id":0,"node":$FIND}},{"do":{"verb":"put_counters","parts":[{"on":{"set":"past","of":{"past":"kept","id":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"fixed","value":"1"}}]}}]}
ua|{"seq":[{"keep":{"id":0,"node":$FIND}},{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"count","set":{"set":"past","of":{"past":"kept","id":0}}}}}]}
ua|{"seq":[{"keep":{"id":0,"node":$FIND}},{"do":{"verb":"untap","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"is_not","object":{"ref":"past","of":{"past":"kept","id":0},"role":"objects"}}]}}}]}
ex|{"do":{"verb":"search","player":$YS,"search":{"filter":[{"atom":"type","kind":"land"},{"atom":"basic"}],"maximum":{"amount":"fixed","value":"1"},"to":{"to":"owner_hand"}}}}
ex|{"do":{"verb":"partition_library_top","player":$YS,"amount":{"amount":"fixed","value":"2"},"destination":"graveyard"}}
type|{"choose":{"var":0,"chooser":{"by":"vote","starting":$YS},"domain":{"domain":"words","words":["a"]},"body":$G1S}}
type|{"choose":{"var":0,"chooser":{"by":"vote","starting":$YS},"domain":{"domain":"words","words":["a","a"]},"body":$G1S}}
type|{"choose":{"var":0,"chooser":{"by":"vote","starting":$YS},"domain":{"domain":"words","words":["a","b"]},"body":{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"votes","var":0,"word":2}}}}}
type|{"choose":{"var":0,"chooser":{"by":"vote","starting":$YS},"domain":{"domain":"objects","set":$BC,"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":$G1S}}
scope|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"votes","var":0,"word":1}}}
"#,
        &e,
    );
    let gy = r#"{"set":"matching","zone":{"zone":"graveyards"},"filter":[]}"#;
    let choose: Node = k(&r#"{"choose":{"var":1,"chooser":{"by":"decision","player":$YS},"domain":{"domain":"objects","set":$GY,"minimum":{"amount":"count","set":$GY},"maximum":{"amount":"count","set":$GY}},"body":{"for_each":{"var":2,"over":{"over":"objects","set":{"set":"pool","pool":{"ref":"bound_var","id":1}}},"body":{"do":{"verb":"gain_life","player":{"player":"owner_of","object":{"ref":"bound_var","id":2}},"amount":{"amount":"count","set":{"set":"one","object":{"ref":"bound_var","id":2}}}}}}}}}"#.replace("$GY", gy));
    let ctrl = Node::If {
        condition: k(&r#"{"cond":"all","conditions":[{"cond":"exists","set":$GY},{"cond":"not","condition":{"cond":"compare","left":{"amount":"history","query":{"window":"committed_cast","player":"any","event":{"event":"cast","filter":{"paid_cost":{"own":[{"printed":0}]}}},"aggregate":{"aggregate":"count"}}},"cmp":"at_least","right":{"amount":"fixed","value":"1"}}},{"cond":"compare","left":{"amount":"var","of":{"ref":"announced_x"}},"cmp":"at_least","right":{"amount":"fixed","value":"1"}}]}"#.replace("$GY", gy)),
        then: Box::new(Node::Seq(vec![k(r#"{"optional":{"chooser":$YS,"node":{"do":{"verb":"lose_life","player":$YS,"amount":{"amount":"fixed","value":"1"}}}}}"#), choose.clone()])),
        otherwise: Some(Box::new(k(r#"{"seq":[{"unless_pays":{"payer":$YS,"payment":{"term":"pay_life","amount":{"amount":"fixed","value":"1"}},"node":{"do":{"verb":"lose_life","player":$YS,"amount":{"amount":"fixed","value":"1"}}}}},{"unless_pays":{"payer":$YS,"payment":{"term":"mana","cost":{"generic":{"amount":"var","of":{"ref":"announced_x"}},"colored":[]}},"node":{"do":{"verb":"lose_life","player":$YS,"amount":{"amount":"fixed","value":"1"}}}}}]}"#))),
    };
    let req = check(&ctrl, &ex).unwrap();
    let exp = BTreeSet::from([
        Capability::KernelControlV1,
        Capability::LifeGainV1,
        Capability::LifeLossV1,
        Capability::ResolutionObjectChoiceV1,
    ]);
    assert!(
        req.announced_x && req.capabilities == exp && req.capabilities == node_capabilities(&ctrl)
    );
    assert!(matches!(
        check(
            &Node::Optional {
                chooser: k("$YS"),
                up_to: false,
                node: Box::new(choose)
            },
            &ex
        ),
        Err(KirError::Unaudited(_))
    ));
    let ll: Node =
        k(r#"{"do":{"verb":"lose_life","player":$OS,"amount":{"amount":"fixed","value":"1"}}}"#);
    assert_eq!(
        node_capabilities(&ll),
        BTreeSet::from([Capability::LifeLossV1, Capability::SacrificeV1])
    );
    let blank = || Box::new(SpellProgram::instructions(SpellTiming::Instant));
    let del = Node::Delayed {
        event: DelayedEvent::step(
            mtg_contracts::BeginningStep::End,
            PlayerExpr::EachPlayer,
            false,
        ),
        capture_from: None,
        capture_event_object: None,
        capture_target: None,
        program: blank(),
    };
    let rfl = Node::Reflexive {
        when: ReflexiveWhen::Paid,
        program: blank(),
    };
    assert!(
        matches!(check(&del, &e), Err(KirError::Unaudited(_)))
            && matches!(check(&rfl, &e), Err(KirError::Unaudited(_)))
    );
    let dc = check(&k(r#"{"do":{"verb":"destroy","what":$BC}}"#), &e)
        .unwrap()
        .capabilities;
    let da = check(&k(r#"{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"artifact"}]}}}"#), &e).unwrap().capabilities;
    assert!(
        dc == BTreeSet::from([Capability::DestroyCreatureV1])
            && da == BTreeSet::from([Capability::BoardWipesV1])
    );
    let mvx = check(&k(r#"{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"mana_value","cmp":"at_most","value":{"amount":"var","of":{"ref":"announced_x"}}}]}}}"#), &ex).unwrap();
    assert!(
        mvx.announced_x
            && k::<Pred>(r#"[{"atom":"controlled_by","player":$YS}]"#).names_you()
            && !k::<Pred>("$C").names_you()
    );
    let opt_d: Node =
        k(r#"{"optional":{"chooser":$YS,"node":{"do":{"verb":"destroy","what":$T0}}}}"#);
    let ch = check(
        &opt_d,
        &spell(&target(TargetDomain::BattlefieldPermanent, false)),
    )
    .unwrap();
    assert!(
        ch.tiers == Tiers::EXECUTES
            && ch.capabilities.contains(&Capability::KernelControlV1)
            && check(&opt_d, &e).is_err()
    );
    run_table(
        r#"
ex|{"optional":{"chooser":{"player":"controller_of","object":{"ref":"target","slot":0}},"node":{"seq":[{"do":{"verb":"search","player":{"player":"controller_of","object":{"ref":"target","slot":0}},"search":{"filter":[{"atom":"type","kind":"land"},{"atom":"basic"}],"maximum":{"amount":"fixed","value":"1"},"to":{"to":"battlefield","controller":{"player":"controller_of","object":{"ref":"target","slot":0}},"tapped":true}}}},{"do":{"verb":"shuffle","player":{"player":"controller_of","object":{"ref":"target","slot":0}}}}]}}}
"#,
        &spell(&ct),
    );
    let vote: Node = k(
        r#"{"choose":{"var":0,"chooser":{"by":"vote","starting":$YS},"domain":{"domain":"words","words":["death","torture"]},"body":{"seq":[{"if":{"condition":{"cond":"compare","left":{"amount":"votes","var":0,"word":0},"cmp":"at_least","right":{"amount":"sum","terms":[{"amount":"votes","var":0,"word":1},{"amount":"fixed","value":"1"}]}},"then":{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"fixed","value":"4"}}}}},{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"times","factor":"3","of":{"amount":"votes","var":0,"word":1}}}}]}}}"#,
    );
    assert!(check(&vote, &e).is_ok() && node_capabilities(&vote).contains(&Capability::VoteV1));
    run_table(
        r#"
ok|{"do":{"verb":"gain_life","player":{"player":"where","players":{"player":"each_player"},"var":2,"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"bound_var","id":2}},"players":$YS}}},"amount":{"amount":"fixed","value":"1"}}}
ok|{"if":{"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"active_player"}},"players":$YS}},"then":$G1S}}
scope|{"do":{"verb":"gain_life","player":{"player":"where","players":{"player":"each_player"},"var":2,"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"bound_var","id":3}},"players":$YS}}},"amount":{"amount":"fixed","value":"1"}}}
condition:negated_absent|{"if":{"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"active_player"}},"players":{"player":"is","who":{"ref":"target","slot":0}}}},"then":$G1S}}
ua|{"do":{"verb":"gain_life","player":{"player":"where","players":{"player":"each_player"},"var":2,"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"bound_var","id":2}},"players":{"player":"where","players":{"player":"each_player"},"var":3,"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"bound_var","id":3}},"players":$YS}}}}}},"amount":{"amount":"fixed","value":"1"}}}
ok|{"inspect":{"var":3,"viewer":$YS,"source":{"from":"library_top","player":$OS,"count":{"amount":"fixed","value":"1"},"until":{"filter":[{"atom":"type","kind":"land"}],"found":4}},"visibility":"public","body":{"seq":[{"do":{"verb":"move","what":{"set":"revealed","var":3,"filter":[]},"to":{"to":"owner_graveyard"}}}]}}}
ua|{"inspect":{"var":3,"viewer":$YS,"source":{"from":"library_top","player":$OS,"count":{"amount":"fixed","value":"1"},"until":{"filter":[{"atom":"type","kind":"land"}],"found":4}},"visibility":"public","body":{"seq":[{"do":{"verb":"move","what":{"set":"revealed","var":4,"filter":[]},"to":{"to":"owner_graveyard"}}}]}}}
ua|{"inspect":{"var":3,"viewer":$YS,"source":{"from":"library_top","player":$OS,"count":{"amount":"fixed","value":"1"}},"visibility":"public","body":{"seq":[{"do":{"verb":"move","what":{"set":"revealed","var":3,"filter":[]},"to":{"to":"owner_graveyard"}}}]}}}
type|{"do":{"verb":"gain_life","player":{"player":"opponents_of","of":{"player":"each_player"}},"amount":{"amount":"fixed","value":"1"}}}
ua|{"if":{"condition":{"cond":"among","player":$YS,"players":{"player":"is","who":{"ref":"active_player"}}},"then":$G1S}}
ua|{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"life_of","player":{"player":"where","players":{"player":"each_player"},"var":2,"condition":{"cond":"not","condition":{"cond":"among","player":{"player":"is","who":{"ref":"bound_var","id":2}},"players":$YS}}}}}}
a vote starts with its controller|{"choose":{"var":0,"chooser":{"by":"vote","starting":{"player":"is","who":{"ref":"target","slot":0}}},"domain":{"domain":"words","words":["a","b"]},"body":{"do":{"verb":"gain_life","player":$YS,"amount":{"amount":"votes","var":0,"word":1}}}}}
"#,
        &spell(&pt),
    );
}

#[test]
fn continuous_durations_tiers_conditions_choices_reflexives_and_names() {
    // CR 400.7h: the live spell can receive a grant, but the move
    // executor cannot yet retire it through a step result.
    run_table(
        r#"ua|{"seq":[{"keep":{"id":0,"node":{"do":{"verb":"play","what":$SRC,"action":"play","cost":{"cost":"free"}}}}},{"do":{"verb":"move","what":{"set":"past","of":{"past":"kept","id":0},"reached":{"zone":"stack"}},"to":{"to":"owner_hand"}}}]}"#,
        &Env {
            source_zone: FZ::Exile,
            ..trig(&[], None)
        },
    );
    let ct = target(TargetDomain::BattlefieldPermanent, true);
    // Granted triggers have no printed index to record a once-per-turn use.
    let mut a = mtg_contracts::TriggeredAbility::suspend_upkeep(0);
    let TriggerCondition::Event { once_each_turn, .. } = &mut a.condition else {
        panic!("suspend upkeep is an event trigger");
    };
    *once_each_turn = true;
    let limited = Node::Seq(vec![
        k::<Node>(r#"{"do":{"verb":"move","what":$T0,"to":{"to":"exile"}}}"#).keep(0),
        Node::Do(Verb::Continuous {
            what: SetExpr::Past {
                of: Past::Kept { id: 0 },
                reached: Some(ZoneExpr::Exile),
                filter: Pred::default(),
            },
            changes: vec![Change::GrantAbility {
                ability: GrantedAbility::Triggered(a),
            }],
            until: Until::Indefinite,
        }),
    ]);
    assert!(matches!(
        check(&limited, &spell(&ct)),
        Err(KirError::Type(_))
    ));
    let mut env = spell(&ct);
    (env.context, env.source_zone) = (Context::Triggered, FZ::Graveyard);
    let bf = Env {
        source_zone: FZ::Battlefield,
        ..env
    };
    for chg in [
        r#"[{"change":"controller","player":$YT}]"#,
        r#"[{"change":"power_toughness","power":{"amount":"fixed","value":"1"},"toughness":{"amount":"fixed","value":"1"}}]"#,
    ] {
        let tpl = r#"{"do":{"verb":"continuous","what":$W,"changes":$X,"until":"end_of_turn"}}"#;
        let src: Node = k(&tpl.replace("$W", "$SRC").replace("$X", chg));
        assert!(
            matches!(check(&src, &env), Err(KirError::Unaudited(_))) && check(&src, &bf).is_ok()
        );
        check(&k(&tpl.replace("$W", "$T0").replace("$X", chg)), &env).unwrap();
    }
    run_table(
        r#"ua|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"subtypes","op":"add","family":"creature","subtypes":[]}],"until":"end_of_turn"}}"#,
        &spell(&ct),
    );
    let pt = target(TargetDomain::BattlefieldPermanent, false);
    let ab = trig(&pt, None);
    run_table(
        r#"
ok|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"add_keywords","keywords":["indestructible"]}],"until":{"as_long_as":{"cond":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"controlled_by","player":$YT}]}}}}}
ok|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"power_toughness","power":{"amount":"fixed","value":"-5"},"toughness":{"amount":"fixed","value":"0"}}],"until":"controller_next_turn"}}
keyword grant bound reads its recipient|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"add_keywords","keywords":["indestructible"]}],"until":{"as_long_as":{"cond":{"cond":"exists","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"is","object":{"ref":"source"}},{"atom":"attached_to","host":{"ref":"target","slot":0}}]}}}}}}
ua|{"do":{"verb":"install_rule","rule":{"rule":"damage_cant_be_prevented","event":{"kind":"all"}},"until":"controller_next_turn"}}
keyword grant duration|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"add_keywords","keywords":["indestructible"]}],"until":"end_of_combat"}}
pump duration|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"power_toughness","power":{"amount":"fixed","value":"-5"},"toughness":{"amount":"fixed","value":"0"}}],"until":{"as_long_as":{"cond":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"controlled_by","player":$YT}]}}}}}
end of combat outside a combat phase|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"power_toughness","power":{"amount":"fixed","value":"-5"},"toughness":{"amount":"fixed","value":"0"}}],"until":"end_of_combat"}}
"#,
        &ab,
    );
    let atk = EventPattern::AttacksUnblocked {
        attacker: Pred::source(),
    };
    let combat = Env {
        event: Some(&atk),
        in_combat: atk.only_in_combat(),
        ..ab
    };
    run_table(
        r#"ok|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"power_toughness","power":{"amount":"fixed","value":"-5"},"toughness":{"amount":"fixed","value":"0"}}],"until":"end_of_combat"}}"#,
        &combat,
    );

    use ContinuousKind as K;
    let as_src: Until = k(
        r#"{"as_long_as":{"cond":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"controlled_by","player":$YT}]}}}"#,
    );
    let us = [
        Until::EndOfTurn,
        Until::ControllerNextTurn,
        Until::EndOfControllerNextTurn,
        Until::EndOfCombat,
        as_src,
        Until::Indefinite,
    ];
    for (kind, row) in [
        (K::Control, [true, false, true, false, true, true]),
        (K::Pump, [true, true, false, true, false, false]),
        (K::Grant, [true, true, true, false, true, false]),
        (K::Setter, [true, true, false, true, true, true]),
        (K::PoolSubtypes, [false, false, false, false, false, true]),
    ] {
        assert!(us.iter().zip(row).all(|(u, e)| kind.admits_until(u) == e));
    }
    let anim: Vec<Change> = k(
        r#"[{"change":"add_types","kinds":["creature"]},{"change":"set_power_toughness","power":{"amount":"fixed","value":"2"},"toughness":{"amount":"fixed","value":"2"}}]"#,
    );
    let vamp: Change =
        k(r#"{"change":"subtypes","op":"add","family":"creature","subtypes":["Vampire"]}"#);
    let lose = Change::RemoveAllAbilities {
        except_own_grants: false,
    };
    let r = |c: Vec<Change>, u| ContinuousKind::duration_refusal(&SetExpr::target(0), &c, &u);
    assert!(
        r(anim.clone(), Until::Indefinite).is_none()
            && r(
                [anim.clone(), vec![vamp.clone()]].concat(),
                Until::Indefinite
            )
            .is_none()
    );
    assert_eq!(
        r(vec![vamp], Until::Indefinite),
        Some("creature subtypes duration")
    );
    assert_eq!(
        r(vec![lose.clone()], Until::Indefinite),
        Some("ability loss duration")
    );
    assert!(r(vec![lose], Until::EndOfTurn).is_none());

    let mut val = serde_json::to_value(k::<Node>("$G1S")).unwrap();
    val["do"]["extra"] = 1.into();
    assert!(
        serde_json::from_value::<Node>(val).is_err()
            && serde_json::from_str::<Node>(r#"{"do":{"verb":"levitate"}}"#).is_err()
    );
    use ExecutionTier as T;
    assert!(
        Tiers::HOSTING.admits(T::Hosting)
            && !Tiers::HOSTING.admits(T::Search)
            && !Tiers::SEARCH_HOSTING.admits(T::HeadlessQualified)
    );
    assert_eq!(Tiers::HOSTING.meet(Tiers::SEARCH_HOSTING), Tiers::HOSTING);
    let raw = include_str!("../../../tests/fixtures/expected-ir.json");
    let mut b = mtg_contracts::Catalog::read(raw)
        .unwrap()
        .definitions
        .into_iter()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    assert!(
        definition_tiers(&b).unwrap() == Tiers::ALL
            && unqualified(&b, T::Hosting).unwrap() == (vec![], false)
    );
    b.keywords.push(KeywordAbility::Flying);
    assert!(
        definition_tiers(&b).unwrap() == Tiers::HOSTING
            && unqualified(&b, T::Search).unwrap().0 == [Capability::FlyingV1]
    );
    b.keywords.clear();
    let mut p = SpellProgram::instructions(SpellTiming::Instant);
    p.instructions.push(Instruction::Kernel {
        node: k(
            r#"{"do":{"verb":"gain_life","player":$OT,"amount":{"amount":"fixed","value":"1"}}}"#,
        ),
        source_block: 0,
    });
    b.triggered.push(mtg_contracts::TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FZ::Battlefield,
        condition: TriggerCondition::on(EventPattern::self_enters()),
        program: p,
    });
    let dt = definition_tiers(&b).unwrap();
    assert!(
        dt.admits(T::Executes)
            && !dt.admits(T::HeadlessQualified)
            && unqualified(&b, T::HeadlessQualified).unwrap().1
    );

    struct Scope(bool);
    impl ResolutionScope for Scope {
        fn membership(&self, _: &PlayerExpr, _: &PlayerExpr, _: bool) -> Result<(), KirError> {
            Err(KirError::Unaudited("m".into()))
        }
        fn amount(&self, _: &Amount, _: &[u32]) -> Result<(), KirError> {
            Ok(())
        }
        fn set(&self, _: &SetExpr) -> Result<(), KirError> {
            Ok(())
        }
        fn object(&self, _: &Ref, _: &Pred) -> Result<(), KirError> {
            self.0
                .then_some(())
                .ok_or_else(|| KirError::Unaudited("o".into()))
        }
        fn decision(&self, _: Past) -> Result<bool, KirError> {
            self.object(&Ref::Source, &Pred::default()).map(|()| false)
        }
        fn whole_declaration(&self) -> bool {
            self.0
        }
    }
    let (upkeep, open_s, closed_s) = (EventPattern::your_upkeep(), Scope(true), Scope(false));
    let own =
        k(r#"{"event":"cast","caster":$YT,"spell":[{"atom":"is","object":{"ref":"source"}}]}"#);
    let site = |tag: &str| match tag {
        "act" => CondSite::Activation { source: true },
        "act0" => CondSite::Activation { source: false },
        "trig" => CondSite::Trigger { pattern: &upkeep },
        "cast" => CondSite::Trigger { pattern: &own },
        "dur" => CondSite::Duration {
            recipient: None,
            single: false,
        },
        "stat" => CondSite::Static,
        "ent" => CondSite::Entry,
        "open" => CondSite::Resolution { scope: &open_s },
        "closed" => CondSite::Resolution { scope: &closed_s },
        _ => unreachable!(),
    };
    for l in lines(
        r#"
ok|act,trig|{"cond":"compare","left":{"amount":"history","query":{"window":"turn","player":"controller","event":{"event":"life","gain":true},"aggregate":{"aggregate":"sum","field":{"field":"amount"}}}},"cmp":"at_least","right":{"amount":"fixed","value":"1"}}
ok|act,open|{"cond":"measured","measure":{"measure":"life_above_starting"},"cmp":"at_least","value":"4294967296"}
err|act,trig,open|{"cond":"measured","measure":{"measure":"life_above_starting"},"cmp":"at_least","value":"0"}
err|trig|{"cond":"measured","measure":{"measure":"life_above_starting"},"cmp":"at_least","value":"7"}
ok|trig,cast|{"cond":"exists","set":{"set":"matching","zone":{"zone":"hand","of":$YT},"filter":[]}}
err|trig|{"cond":"exists","set":{"set":"matching","zone":{"zone":"hand","of":$YT},"filter":[{"atom":"token"}]}}
ok|trig|{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"tapped"}]}
err|act0,cast|{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"tapped"}]}
ok|act|{"cond":"not","condition":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"tapped"}]}}
err|trig|{"cond":"not","condition":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"tapped"}]}}
ok|dur|{"cond":"exists","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"is","object":{"ref":"source"}}]}}
err|stat|{"cond":"exists","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"is","object":{"ref":"source"}}]}}
err|dur|{"cond":"satisfies","object":{"ref":"target","slot":0},"filter":[{"atom":"controlled_by","player":$YT}]}
err|dur|{"cond":"exists","set":{"set":"matching","zone":{"zone":"graveyard","of":$YT},"filter":[]}}
ok|open|{"cond":"all","conditions":[{"cond":"exists","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[]}},{"cond":"satisfies","object":{"ref":"target","slot":0},"filter":$C}]}
ok|open|{"cond":"past","of":{"past":"kept","id":0},"is":"accepted"}
err|closed,stat,ent,dur|{"cond":"past","of":{"past":"kept","id":0},"is":"accepted"}
ok|open|{"cond":"declared_attackers","defender":{"player":{"test":"player","who":$YS}},"read":"current","cmp":"at_least","count":2}
err|closed,trig,cast,act,stat,ent,dur|{"cond":"declared_attackers","defender":{"player":{"test":"player","who":$YS}},"read":"current","cmp":"at_least","count":2}
err|open|{"cond":"among","player":{"player":"is","who":{"ref":"active_player"}},"players":$YS}
err|open|{"cond":"all","conditions":[]}
"#,
    ) {
        let s: Vec<_> = l.splitn(3, '|').collect();
        let cond: Cond = k(s[2]);
        for tag in s[1].split(',') {
            assert_eq!(
                check_cond(site(tag), &cond).is_ok(),
                s[0] == "ok",
                "{tag} {l}"
            );
        }
    }
    run_table(
        r#"ua|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"controller","player":$YS}],"until":{"as_long_as":{"cond":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"controlled_by","player":$YS}]}}}}}"#,
        &spell(&pt),
    );
    run_table(
        r#"ok|{"do":{"verb":"continuous","what":$T0,"changes":[{"change":"controller","player":$YT}],"until":{"as_long_as":{"cond":{"cond":"satisfies","object":{"ref":"source"},"filter":[{"atom":"controlled_by","player":$YT}]}}}}}"#,
        &ab,
    );

    let enters = EventPattern::self_enters();
    // CR 903.8: an event's spell has a command-zone cast count only where the event supplies it.
    let spent: EventPattern = k(r#"{"event":"mana_spent","spell":[]}"#);
    let gain = Node::Do(Verb::GainLife {
        player: PlayerExpr::you(Context::Triggered),
        amount: HistoryQuery::event_command_casts().amount(),
    });
    assert!(check(&gain, &trig(&[], Some(&spent))).is_ok());
    assert!(check(&gain, &trig(&[], Some(&enters))).is_err());
    let env = trig(&[], Some(&enters));
    let copies = |n: &Node| {
        let mut out = BTreeSet::new();
        mtg_contracts::kir::copy_capabilities(&[], n, &mut out);
        out
    };
    let pop: Node = k(
        r#"{"choose":{"var":0,"chooser":{"by":"decision","player":$YT},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"},{"atom":"controlled_by","player":$YT},{"atom":"token"}]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":{"token":"copy","original":{"ref":"bound_var","id":0}}}]}}}}"#,
    );
    let pr = check(&pop, &env).unwrap();
    assert!(
        pr.capabilities.contains(&Capability::PopulateV1)
            && pr.capabilities == node_capabilities(&pop)
            && copies(&pop).is_empty()
    );
    let perm: Node = k(
        r#"{"choose":{"var":0,"chooser":{"by":"decision","player":$YT},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"},{"atom":"controlled_by","player":$YT}]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":{"token":"copy","original":{"ref":"bound_var","id":0}}}]}}}}"#,
    );
    assert!(
        check(&perm, &env).is_ok()
            && copies(&perm) == BTreeSet::from([Capability::PermanentCopyTokensV1])
    );
    // CR 608.2f: an object for-each member classifies like a chosen one.
    let each: Node = k(
        r#"{"for_each":{"var":0,"over":{"over":"objects","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"},{"atom":"controlled_by","player":$YT}]}},"body":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":{"token":"copy","original":{"ref":"bound_var","id":0}}}]}}}}"#,
    );
    assert_eq!(
        copies(&each),
        BTreeSet::from([Capability::PermanentCopyTokensV1])
    );
    let lw: Node = k(
        r#"{"seq":[{"keep":{"id":0,"node":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":$GERM}]}}}},{"choose":{"var":0,"chooser":{"by":"decision","player":{"player":"controller_of","object":{"ref":"source"}}},"domain":{"domain":"objects","set":{"set":"past","of":{"past":"kept","id":0},"reached":{"zone":"battlefield"}},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"attach","what":{"ref":"source"},"to":{"ref":"bound_var","id":0}}}}}]}"#,
    );
    assert!(
        check(&lw, &env)
            .unwrap()
            .capabilities
            .contains(&Capability::AttachmentsV1)
    );
    run_table(
        r#"
ua|{"choose":{"var":0,"chooser":{"by":"decision","player":$YT},"domain":{"domain":"objects","set":{"set":"matching","zone":{"zone":"graveyard","of":$YT},"filter":[]},"minimum":{"amount":"fixed","value":"1"},"maximum":{"amount":"fixed","value":"1"}},"body":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":{"token":"copy","original":{"ref":"bound_var","id":0}}}]}}}}
ua|{"seq":[{"keep":{"id":0,"node":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":$GERM}]}}}},{"choose":{"var":0,"chooser":{"by":"decision","player":$YT},"domain":{"domain":"objects","set":{"set":"past","of":{"past":"kept","id":0},"reached":{"zone":"battlefield"}},"minimum":{"amount":"fixed","value":"0"},"maximum":{"amount":"fixed","value":"2"}},"body":{"do":{"verb":"attach","what":{"ref":"source"},"to":{"ref":"bound_var","id":0}}}}}]}
"#,
        &env,
    );
    let rec: TokenSpec = k("$GERM");
    let at = |raw, p: &[u32]| {
        Instruction::Kernel {
            node: k(raw),
            source_block: 0,
        }
        .token_parts_at(p)
        .and_then(|parts| parts.first())
        .map(|p| p.token.clone())
    };
    let opt = r#"{"seq":[$G1T,{"optional":{"chooser":$YT,"node":{"do":{"verb":"create_tokens","controller":$YT,"parts":[{"count":{"amount":"fixed","value":"1"},"token":$GERM}]}}}}]}"#;
    let eopp = r#"{"for_each":{"var":1,"over":{"over":"players","players":$OT},"body":{"do":{"verb":"create_tokens","controller":{"player":"is","who":{"ref":"bound_var","id":1}},"parts":[{"count":{"amount":"fixed","value":"1"},"token":$GERM}]}}}}"#;
    assert!(
        at(opt, &[1, 0]) == Some(rec.clone())
            && at(opt, &[1]).is_none()
            && at(eopp, &[0]) == Some(rec)
    );
    assert!(
        at(
            &format!(r#"{{"optional":{{"chooser":$YT,"node":{eopp}}}}}"#),
            &[0, 0]
        )
        .is_none()
    );

    let mut rprog = SpellProgram::instructions(SpellTiming::Instant);
    rprog.instructions.push(Instruction::Kernel {
        node: k("$G1T"),
        source_block: 0,
    });
    let refl = Node::Reflexive {
        when: ReflexiveWhen::Did {
            of: Past::Kept { id: 0 },
        },
        program: Box::new(rprog),
    };
    for (w, raw) in lines(r#"
ok|{"optional":{"chooser":$YT,"node":{"do":{"verb":"mill","player":$YT,"amount":{"amount":"fixed","value":"4"}}}}}
reflexive trigger producer|{"if_pays":{"payer":$YT,"payment":{"term":"mana","cost":{"generic":{"amount":"fixed","value":"1"},"colored":[]}},"required":false,"node":{"do":{"verb":"mill","player":$YT,"amount":{"amount":"fixed","value":"4"}}}}}
reflexive trigger performed verb|{"do":{"verb":"draw","player":$YT,"amount":{"amount":"fixed","value":"1"}}}
reflexive trigger actor|{"do":{"verb":"mill","player":$OT,"amount":{"amount":"fixed","value":"4"}}}
"#).map(|l| l.split_once('|').unwrap()) {
        let res = check(&Node::Seq(vec![k::<Node>(raw).keep(0), refl.clone()]), &env);
        if w == "ok" { res.unwrap(); } else { assert_eq!(res.unwrap_err(), KirError::Unaudited(w.into())); }
    }
    let na = Node::Seq(vec![
        k::<Node>(r#"{"do":{"verb":"mill","player":$YT,"amount":{"amount":"fixed","value":"4"}}}"#)
            .keep(0),
        k("$G1T"),
        refl,
    ]);
    assert_eq!(
        check(&na, &env).unwrap_err(),
        KirError::Unaudited("reflexive trigger producer adjacency".into())
    );

    let e = spell(&[]);
    assert!(!damage_source_pred_valid(&Pred(vec![Atom::ControlledBy {
        player: PlayerExpr::Is {
            who: Ref::AttachedPlayer
        }
    }])));
    for raw in [
        r#"[{"atom":"named","name":"Clever Conjurer"}]"#,
        r#"[{"atom":"not_named","name":"Clever Conjurer"}]"#,
    ] {
        let f: Pred = k(raw);
        let tpl = r#"{"do":{"verb":"destroy","what":{"set":"matching","zone":{"zone":"battlefield"},"filter":$F}}}"#;
        assert_eq!(
            check(&k(&tpl.replace("$F", raw)), &e).unwrap().tiers,
            Tiers::EXECUTES
        );
        let c = Amount::Count {
            set: SetExpr::battlefield(f.clone()),
        };
        assert!(pt_modifier_amount(&c) && cda_amount(&c));
        assert!(!damage_source_pred_valid(&f) && !cost_characteristic_predicate(&f, true));
        assert!(matches!(
            check_event(&EventPattern::Dies { object: f.clone() }, false, false),
            Err(KirError::Unaudited(_))
        ));
        assert!(
            check_cond(
                site("act"),
                &Cond::Satisfies {
                    object: Ref::Source,
                    filter: f
                }
            )
            .is_err()
        );
    }
    let golem: mtg_contracts::Characteristics = k(
        r#"{"kind":"creature","subtypes":["Golem"],"basic":false,"legendary":false,"mana_cost":{"generic":"3","colored":[]},"colors":[],"color_identity":[],"power":"3","toughness":"4"}"#,
    );
    for raw in lines(
        r#"
[]
[{"atom":"type","kind":"creature"}]
[{"atom":"subtype","subtype":"Golem"}]
[{"atom":"color","color":"U"}]
[{"atom":"tapped"}]
[{"atom":"mana_value","cmp":"at_most","value":{"amount":"fixed","value":"3"}}]
[{"atom":"any_of","alternatives":[[{"atom":"color","color":"U"}],[{"atom":"any_type","kinds":["instant","sorcery"]}]]}]
[{"atom":"any_of","alternatives":[[{"atom":"color","color":"U"}],[{"atom":"token"}]]}]
"#,
    ) {
        let f: Pred = k(raw);
        let co = f.characteristics_only();
        assert_eq!(co, f.matches_characteristics(&golem).is_some(), "{raw}");
        assert_eq!(
            PlayerAction::Activate {
                abilities: ActivationBan::All,
                sources: Some(f)
            }
            .admitted(),
            co
        );
    }
    assert!(
        PlayerAction::Activate {
            abilities: ActivationBan::NonMana,
            sources: None
        }
        .admitted()
    );
}
