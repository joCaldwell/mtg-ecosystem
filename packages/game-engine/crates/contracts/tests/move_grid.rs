//! One commit only: the move table against the pair lists it replaces.
use mtg_contracts::kir::*;
use mtg_contracts::{FunctioningZone as FZ, *};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn env<'a>(
    context: Context,
    zone: FZ,
    targets: &'a [TargetSpec],
    event: Option<&'a EventPattern>,
) -> Env<'a> {
    Env {
        in_combat: false,
        cast_options: &[],
        given: None,
        linked_type: false,
        aura: true,
        granted: false,
        context,
        source_zone: zone,
        targets,
        event,
        announced_x: false,
        divided: false,
        single_cost_object: false,
        exiles_graveyard_source: false,
        chosen_counter_removal: false,
    }
}

fn you(context: Context) -> Value {
    serde_json::to_value(PlayerExpr::you(context)).unwrap()
}
fn fixed(n: i64) -> Value {
    json!({"amount":"fixed","value":n.to_string()})
}
fn mv(what: &Value, to: &Value) -> Value {
    json!({"do":{"verb":"move","what":what,"to":to}})
}

fn destinations(y: &Value) -> Vec<Value> {
    let owner = |object: Value| json!({"player":"owner_of","object":object});
    let mut controllers = vec![
        y.clone(),
        json!({"player":"each_player"}),
        json!({"player":"is","who":{"ref":"target","slot":0}}),
    ];
    for object in [
        json!({"ref":"source"}),
        json!({"ref":"target","slot":0}),
        json!({"ref":"event_object","role":"zone_change_successor"}),
        json!({"ref":"bound_var","id":2}),
    ] {
        controllers.push(owner(object));
    }
    let counters = |kind: &str, n: i64| json!([{"counter":{"counter":kind},"amount":fixed(n)}]);
    let plus = json!([{"counter":{"counter":"power_toughness","power":1,"toughness":1},"amount":fixed(1)}]);
    let plus = if serde_json::from_value::<Vec<EntryCounter>>(plus.clone()).is_ok() {
        plus
    } else {
        counters("plus_one_plus_one", 1)
    };
    let mut out = vec![];
    for to in [
        "owner_hand",
        "owner_graveyard",
        "owner_library_top",
        "owner_library_bottom",
        "owner_library_bottom_random",
        "owner_library_shuffled",
        "one_tapped_rest_owner_hand",
        "exile_until_source_leaves",
    ] {
        out.push(json!({"to":to}));
    }
    out.push(json!({"to":"owner_library_nth","depth":3}));
    out.push(json!({"to":"exile"}));
    out.push(json!({"to":"exile","face_down":true}));
    out.push(json!({"to":"exile","counters":plus}));
    out.push(json!({"to":"exile","counters":counters("loyalty",1)}));
    out.push(json!({"to":"exile","counters":counters("time",0)}));
    out.push(json!({"to":"exile_linked_to_source"}));
    out.push(json!({"to":"exile_linked_to_source","face_down":true}));
    for controller in &controllers {
        out.push(json!({"to":"battlefield","controller":controller}));
        out.push(json!({"to":"battlefield","controller":controller,"tapped":true}));
        out.push(json!({"to":"battlefield","controller":controller,"counters":plus}));
        out.push(json!({"to":"battlefield","controller":controller,"face":"transformed"}));
        out.push(
            json!({"to":"battlefield","controller":controller,"attacking":{"attack":"chosen"}}),
        );
        out.push(json!({"to":"battlefield","controller":controller,"face":{"face_down":{}}}));
        out.push(json!({"to":"battlefield","controller":controller,"face":{"face_down":{"listing":{"types":["land"],"subtypes":[]}}}}));
        out.push(json!({"to":"battlefield_with_effects","controller":controller}));
        out.push(
            json!({"to":"battlefield_with_effects","controller":controller,"counters":plus,
            "changes":[{"change":"add_types","kinds":["artifact"]}]}),
        );
        out.push(
            json!({"to":"battlefield_with_effects","controller":controller,
            "changes":[{"change":"add_keywords","keywords":["haste"]}]}),
        );
    }
    for to in &out {
        if let Err(error) = serde_json::from_value::<Destination>(to.clone()) {
            eprintln!("destination {to}: {error}");
        }
    }
    out.retain(|to| serde_json::from_value::<Destination>(to.clone()).is_ok());
    out
}

fn sets(y: &Value) -> Vec<Value> {
    let one = |object: Value| json!({"set":"one","object":object});
    let mut out: Vec<Value> = [
        json!({"ref":"source"}),
        json!({"ref":"attached_to"}),
        json!({"ref":"source_successor"}),
        json!({"ref":"target","slot":0}),
        json!({"ref":"bound_var","id":2}),
        json!({"ref":"grantor"}),
    ]
    .into_iter()
    .map(one)
    .collect();
    for role in [
        "zone_change_successor",
        "died",
        "entered",
        "left_battlefield",
        "damaged",
        "dealt_damage",
        "attacked",
        "subject",
        "combat_counterpart",
        "chosen",
        "sacrificed",
        "transformed",
    ] {
        out.push(one(json!({"ref":"event_object","role":role})));
        out.push(json!({"set":"event_members","role":role}));
    }
    out.push(json!({"set":"targets","slots":[0]}));
    out.push(json!({"set":"targets","slots":[0,1]}));
    out.push(json!({"set":"linked_exile"}));
    out.push(json!({"set":"damage_sources"}));
    for reached in [
        Value::Null,
        json!({"zone":"exile"}),
        json!({"zone":"battlefield"}),
        json!({"zone":"graveyards"}),
    ] {
        let mut past = json!({"set":"past","of":{"past":"kept","id":0}});
        if !reached.is_null() {
            past["reached"] = reached;
        }
        out.push(past);
    }
    for except in [Value::Null, json!(3)] {
        let mut shown = json!({"set":"revealed","var":2,"filter":[]});
        if !except.is_null() {
            shown["except"] = except;
        }
        out.push(shown);
    }
    out.push(json!({"set":"pool","pool":{"ref":"bound_var","id":2}}));
    let opponents = json!({"player":"opponents_of","of":y});
    let players = [
        y.clone(),
        json!({"player":"each_player"}),
        opponents.clone(),
        json!({"player":"is","who":{"ref":"target","slot":0}}),
        json!({"player":"controller_of","object":{"ref":"target","slot":0}}),
        json!({"player":"owner_of","object":{"ref":"target","slot":0}}),
        json!({"player":"owner_of","object":{"ref":"source"}}),
        json!({"player":"is","who":{"ref":"event_player","role":"damaged_player"}}),
        json!({"player":"is","who":{"ref":"event_player","role":"controller_of_event_object"}}),
    ];
    let mut zones = vec![
        json!({"zone":"anywhere"}),
        json!({"zone":"battlefield"}),
        json!({"zone":"graveyards"}),
        json!({"zone":"exile"}),
        json!({"zone":"stack"}),
        json!({"zone":"not_battlefield"}),
    ];
    for zone in ["graveyard", "hand", "library"] {
        for of in &players {
            zones.push(json!({"zone":zone,"of":of}));
        }
    }
    let creature = json!({"atom":"type","kind":"creature"});
    let filters = [
        json!([]),
        json!([creature]),
        json!([{"atom":"tapped"}]),
        json!([{"atom":"owned_by","player":opponents}]),
        json!([creature,{"atom":"owned_by","player":opponents}]),
        json!([{"atom":"controlled_by","player":y}]),
        json!([{"atom":"shares_value","characteristic":"color","set":one(json!({"ref":"source"}))}]),
        json!([{"atom":"is_not","object":{"ref":"source"}}]),
    ];
    for zone in &zones {
        for filter in &filters {
            out.push(json!({"set":"matching","zone":zone,"filter":filter}));
        }
    }
    for set in &out {
        if let Err(error) = serde_json::from_value::<SetExpr>(set.clone()) {
            eprintln!("set {set}: {error}");
        }
    }
    out.retain(|set| serde_json::from_value::<SetExpr>(set.clone()).is_ok());
    let board = json!({"set":"matching","zone":{"zone":"battlefield"},"filter":[creature]});
    let grave = json!({"set":"matching","zone":{"zone":"graveyard","of":y},"filter":[]});
    let hand = json!({"set":"matching","zone":{"zone":"hand","of":y},"filter":[]});
    let source = one(json!({"ref":"source"}));
    let target = one(json!({"ref":"target","slot":0}));
    let shares = json!({"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"shares_value","characteristic":"color","set":target}]});
    for parts in [
        json!([source, board]),
        json!([source, target]),
        json!([target, board]),
        json!([source, grave]),
        json!([hand, grave]),
        json!([source, hand, grave]),
        json!([target, shares]),
        json!([source, one(json!({"ref":"attached_to"}))]),
        json!([{"set":"targets","slots":[0]}, board]),
        json!([{"set":"targets","slots":[0]}, source]),
        json!([source, source]),
    ] {
        out.push(json!({"set":"union","parts":parts}));
    }
    out
}

/// The move alone and inside everything that binds what it may name.
fn wrappings(y: &Value, step: &Value) -> Vec<Value> {
    let lib = |player: &Value, until: bool| {
        let mut source = json!({"from":"library_top","player":player,"count":fixed(1)});
        if until {
            source["until"] = json!({"filter":[{"atom":"type","kind":"creature"}],"found":2});
        }
        source
    };
    let opponent = json!({"player":"is","who":{"ref":"target","slot":0}});
    let inspect = |var: i64, source: &Value, visibility: &str, body: &Value| json!({"inspect":{"var":var,"viewer":y,"source":source,"visibility":visibility,"body":body}});
    let choose = |chooser: Value, set: &Value, n: i64| {
        json!({"choose":{"var":2,"chooser":chooser,
        "domain":{"domain":"objects","set":set,"minimum":fixed(n),"maximum":fixed(n)},"body":step}})
    };
    let decide = json!({"by":"decision","player":y});
    let grave = json!({"set":"matching","zone":{"zone":"graveyard","of":y},"filter":[]});
    let graves = json!({"set":"matching","zone":{"zone":"graveyards"},"filter":[]});
    let board = json!({"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]});
    let past = |reached: Option<&str>| match reached {
        Some(zone) => json!({"set":"past","of":{"past":"kept","id":0},"reached":{"zone":zone}}),
        None => json!({"set":"past","of":{"past":"kept","id":0}}),
    };
    let each =
        |set: &Value| json!({"for_each":{"var":2,"over":{"over":"objects","set":set},"body":step}});
    let mut out = vec![
        step.clone(),
        json!({"optional":{"chooser":y,"node":step}}),
        choose(json!({"by":"random","player":y}), &grave, 1),
        choose(decide.clone(), &json!({"set":"targets","slots":[0,1]}), 1),
        choose(decide.clone(), &board, 1),
        choose(decide.clone(), &json!({"set":"linked_exile"}), 1),
        choose(
            json!({"by":"each","member":3,"players":{"player":"each_player"}}),
            &json!({"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"controlled_by","player":{"player":"is","who":{"ref":"bound_var","id":3}}}]}),
            1,
        ),
        choose(
            json!({"by":"each","member":3,"players":{"player":"each_player"}}),
            &json!({"set":"matching","zone":{"zone":"graveyard","of":{"player":"is","who":{"ref":"bound_var","id":3}}},"filter":[]}),
            1,
        ),
        each(&graves),
        each(&json!({"set":"linked_exile"})),
        each(&board),
        json!({"bind_objects":{"var":2,"set":board,"body":step}}),
        json!({"bind_objects":{"var":2,"set":grave,"body":step}}),
    ];
    for source in [
        lib(y, false),
        lib(y, true),
        lib(&opponent, false),
        lib(&opponent, true),
        json!({"from":"hand","player":opponent}),
        json!({"from":"hand","player":y}),
    ] {
        for visibility in ["public", "private"] {
            let var = if source.get("until").is_some() { 4 } else { 2 };
            out.push(inspect(var, &source, visibility, step));
            out.push(inspect(
                5,
                &source,
                visibility,
                &choose(
                    decide.clone(),
                    &json!({"set":"revealed","var":5,"filter":[]}),
                    1,
                ),
            ));
        }
        out.push(inspect(
            5,
            &source,
            "unshown",
            &each(&json!({"set":"revealed","var":5,"filter":[]})),
        ));
    }
    let target = json!({"set":"one","object":{"ref":"target","slot":0}});
    let makers = [
        json!({"do":{"verb":"mill","player":y,"amount":fixed(1)}}),
        json!({"do":{"verb":"mill","player":y,"amount":fixed(3)}}),
        json!({"do":{"verb":"exile_library_top","player":y,"amount":fixed(1)}}),
        json!({"do":{"verb":"destroy","what":target}}),
        json!({"do":{"verb":"tap","what":target}}),
        json!({"do":{"verb":"tap","what":board}}),
        json!({"do":{"verb":"untap","what":json!({"set":"one","object":{"ref":"source"}})}}),
        mv(&target, &json!({"to":"exile"})),
        mv(&board, &json!({"to":"exile"})),
        mv(&target, &json!({"to":"owner_hand"})),
        mv(&target, &json!({"to":"battlefield","controller":y})),
        mv(
            &json!({"set":"one","object":{"ref":"source"}}),
            &json!({"to":"exile"}),
        ),
        mv(
            &json!({"set":"one","object":{"ref":"event_object","role":"zone_change_successor"}}),
            &json!({"to":"exile"}),
        ),
    ];
    let program = |take: Value| json!({"delayed":{"event":{"occurs":"next_step","step":"end"},"take":take,"program":{"targets":[],"instructions":[{"node":step,"source_block":"line:0:1"}]}}});
    for maker in &makers {
        let kept = json!({"keep":{"id":0,"node":maker}});
        out.push(json!({"seq":[kept, step]}));
        for reached in [None, Some("exile")] {
            out.push(json!({"seq":[kept, each(&past(reached))]}));
            out.push(json!({"seq":[kept, choose(decide.clone(), &past(reached), 1)]}));
        }
        let kept = json!({"keep":{"id":1,"node":maker}});
        out.push(json!({"seq":[kept, program(json!([{"id":0,"from":{"take":"past","of":{"past":"kept","id":1}}}]))]}));
    }
    out.push(program(json!([{"id":0,"from":{"take":"target","slot":0}}])));
    out.push(program(
        json!([{"id":0,"from":{"take":"event","role":"zone_change_successor"}}]),
    ));
    out
}

#[test]
fn table_equals_lists() {
    let creature = json!([{"atom":"type","kind":"creature"}]);
    let source = json!([{"atom":"is","object":{"ref":"source"}}]);
    let events: Vec<Option<EventPattern>> = [
        json!({"event":"enters","object":source}), json!({"event":"enters","object":creature}),
        json!({"event":"dies","object":creature}), json!({"event":"dies","object":source}),
        json!({"event":"leaves_battlefield","object":source}),
        json!({"event":"any_of","first":{"event":"dies","object":source},"second":{"event":"enters","object":source}}),
        json!({"event":"attacks","attacker":source}),
        json!({"event":"becomes_tapped","object":source}),
        json!({"event":"counter_threshold","object":source,"counter":{"counter":"time"},"threshold":0,"increasing":false}),
        json!({"event":"deals_damage","source":source,"combat":true,"permanent_recipient":creature}),
        json!({"event":"deals_damage","source":source,"combat":true,"recipient":{"player":"each_player"}}),
    ].into_iter().map(|event| match serde_json::from_value(event.clone()) {
        Ok(event) => Some(event),
        Err(error) => { eprintln!("event {event}: {error}"); None }
    }).chain([None]).collect();
    let mut domains = vec![
        TargetDomain::BattlefieldPermanent,
        TargetDomain::ControlledBattlefieldPermanent,
        TargetDomain::OwnGraveyardCard,
        TargetDomain::OwnGraveyardCreatureCard,
        TargetDomain::GraveyardCard {
            opponents_only: false,
        },
        TargetDomain::GraveyardCard {
            opponents_only: true,
        },
        TargetDomain::StackOrBattlefield,
        TargetDomain::stack_spells(),
        TargetDomain::stack_abilities(),
        TargetDomain::AnyPlayer,
        TargetDomain::OpponentPlayer,
        TargetDomain::AnyDamageTarget,
    ];
    domains.push(TargetDomain::Stack {
        classes: vec![StackTargetClass::Spell],
        predicate: Some(Pred(vec![])),
        target_count: None,
    });
    let mut targets = vec![vec![]];
    for domain in &domains {
        for filter in 0..3 {
            for optional in [false, true] {
                let mut one = TargetSpec::new(0, "line:0:1", domain.clone());
                if filter > 0 {
                    one = one.with_filter(PermanentFilter::any().with_types([if filter == 1 {
                        CardKind::Creature
                    } else {
                        CardKind::Artifact
                    }]));
                }
                one.announcement.optional = optional;
                targets.push(vec![one.clone()]);
                for other in [
                    domain,
                    &TargetDomain::BattlefieldPermanent,
                    &TargetDomain::OwnGraveyardCreatureCard,
                ] {
                    if filter == 0 || other == domain {
                        targets.push(vec![
                            one.clone(),
                            TargetSpec::new(1, "line:0:2", other.clone()),
                        ]);
                    }
                }
            }
        }
    }
    let mut contexts = vec![(Context::Spell, FZ::Stack, &None)];
    for zone in [
        FZ::Battlefield,
        FZ::Graveyard,
        FZ::Hand,
        FZ::Exile,
        FZ::Stack,
        FZ::Command,
    ] {
        contexts.push((Context::Activated, zone, &None));
        for event in &events {
            contexts.push((Context::Triggered, zone, event));
        }
    }
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut wrong: BTreeMap<String, usize> = BTreeMap::new();
    let mut total = 0usize;
    let simple = std::env::var("GRID_PART").map_or(0, |part| part.parse::<usize>().unwrap());
    for (context, zone, event) in &contexts {
        let y = you(*context);
        let (sets, places) = (sets(&y), destinations(&y));
        for (at, set) in sets.iter().enumerate() {
            if at % 12 != simple {
                continue;
            }
            let text = set.to_string();
            let names_bound = text.contains("\"id\":0")
                || text.contains("bound_var")
                || text.contains("revealed");
            let names_target = text.contains("target");
            for to in &places {
                let step = mv(set, to);
                let to_text = to.to_string();
                let bound = names_bound && matches!(zone, FZ::Battlefield | FZ::Stack);
                let wrapped = if bound {
                    wrappings(&y, &step)
                } else {
                    vec![step.clone(), json!({"optional":{"chooser":y,"node":step}})]
                };
                let varied = names_target
                    || names_bound && *zone == FZ::Battlefield
                    || to_text.contains("target");
                let choices = if names_target {
                    &targets[..]
                } else if varied {
                    &targets[..12]
                } else {
                    &targets[..2]
                };
                for node in &wrapped {
                    let Ok(node) = serde_json::from_value::<Node>(node.clone()) else {
                        continue;
                    };
                    for targets in choices {
                        let _ = check(&node, &env(*context, *zone, targets, event.as_ref()));
                        for (text, new, old) in GRID.lock().unwrap().drain(..) {
                            total += 1;
                            let mut code = format!("{old:?}");
                            if old.is_ok() {
                                let (what, to) = text.rsplit_once(" -> ").unwrap();
                                let word = |s: &str, n: usize| {
                                    s.split(|c: char| !c.is_alphanumeric())
                                        .filter(|w| !w.is_empty())
                                        .take(n)
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                };
                                code = format!(
                                    "A {} -> {}{}{}",
                                    word(
                                        what,
                                        if what.starts_with("One") {
                                            4
                                        } else if what.starts_with("Match") {
                                            3
                                        } else {
                                            1
                                        }
                                    ),
                                    word(to, 1),
                                    if to.contains("face_down: true") || to.contains("FaceDown") {
                                        " down"
                                    } else {
                                        ""
                                    },
                                    if to.contains("OwnerOf") { " owner" } else { "" }
                                );
                            }
                            *seen.entry((code, String::new())).or_default() += 1;
                            if new != old {
                                let key = format!(
                                    "W|{old:?}|{new:?}|{context:?} {zone:?}|{text}|{:?}|{event:?}",
                                    targets
                                        .iter()
                                        .map(|t| (
                                            &t.domain,
                                            t.filter.is_some(),
                                            t.announcement.optional
                                        ))
                                        .collect::<Vec<_>>()
                                );
                                *wrong.entry(key).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    for ((code, _), count) in &seen {
        println!("{count:>9} {code}");
    }
    println!("{total} moves, {} wrong", wrong.len());
    for text in wrong.keys() {
        println!("{text}");
    }
}
