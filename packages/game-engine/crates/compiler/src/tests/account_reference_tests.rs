//! Synthetic proved accounts exercise the reference table: each resolved role
//! either has a lowering in its block or rejects naming the role and block.
use super::*;
use serde_json::{Value, json};

/// One triggered block whose "that player" resolves to an event player.
fn event_player_block(role: &str, scope: Option<&str>) -> resolution::Resolution {
    let mut entry =
        json!({"path":"/effects/0/steps/0/who","ref":{"ref":"event-player","role":role}});
    if let Some(scope) = scope {
        entry["scope"] = json!(scope);
    }
    let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
        "blocks":[{"refs":[entry],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
    resolution::Resolution::proved(serde_json::from_value(card).unwrap())
}

#[test]
fn kernel_event_players_belong_to_the_trigger_that_supplies_them() {
    let block = |trigger: Value| {
        json!([{"kind":"triggered","trigger":trigger,"effects":[{"steps":[{"effect":"lose-life",
            "who":{"player":"that-player"},"amount":{"amount":"fixed","value":1}}]}]}])
    };
    let upkeep = block(json!({"trigger":"phase","phase":"upkeep","whose":"each-player"}));
    let cast =
        block(json!({"trigger":"cast","who":{"player":"an-opponent"},"what":{"cls":"spell"}}));
    let draws = block(json!({"trigger":"draws","who":{"player":"an-opponent"}}));
    // CR 102.1, 603.2: the account's spelling is the kernel role the trigger supplies.
    for (role, trigger, condition) in [
        (
            "active-player",
            "phase",
            TriggerCondition::on(EventPattern::StepBegins {
                step: BeginningStep::Upkeep,
                active: PlayerExpr::EachPlayer,
            }),
        ),
        (
            "caster",
            "cast",
            TriggerCondition::on(EventPattern::Cast {
                caster: PlayerExpr::EachOpponent,
                spell: Pred::default(),
                nth: None,
                targets_source: false,
                target: Pred::default(),
            }),
        ),
        (
            "draws",
            "draws",
            TriggerCondition::on(EventPattern::Draws {
                player: PlayerExpr::EachOpponent,
                nth: None,
            }),
        ),
    ] {
        let (kernel, supplier) = resolution::kernel_event_player(role).unwrap();
        assert_eq!(
            (Some(kernel), supplier),
            (kir::event_player_role(&condition), trigger)
        );
    }
    assert_eq!(
        resolution::kernel_event_player("activating-player").map(|(role, _)| role),
        Some(kir::EventPlayerRole::ActivatingPlayer)
    );
    assert!(
        event_player_block("active-player", None)
            .references(&upkeep)
            .is_ok()
    );
    assert!(event_player_block("caster", None).references(&cast).is_ok());
    // A kernel role under another trigger, or borrowed from a nested ability.
    for (role, scope, ability) in [
        ("active-player", None, &cast),
        ("caster", None, &upkeep),
        ("draws", None, &cast),
        ("active-player", Some("/effects/0/steps/0"), &upkeep),
        ("activating-player", None, &draws),
    ] {
        assert!(
            matches!(
                event_player_block(role, scope).references(ability),
                Err(f) if f.path == "resolution"
            ),
            "{role} {scope:?}"
        );
    }
    assert!(event_player_block("draws", None).references(&draws).is_ok());
}

/// One block with a single resolved reference entry.
fn reference_block(path: &str, resolved: Value) -> resolution::Resolution {
    let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
        "blocks":[{"refs":[{"path":path,"ref":resolved}],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
    resolution::Resolution::proved(serde_json::from_value(card).unwrap())
}

#[test]
fn reference_table_rows_name_the_role_and_block_they_reject() {
    let code = |r: Result<(), Failure>| {
        r.err()
            .map(|f| crate::coverage::reason_code(&f.path, &f.reason, None))
    };
    let pump = |what: Value| json!([{"kind":"static","effect":{"static":"modify","what":what,"modifiers":[]}}]);
    // CR 109.5: "you" is the block's own controller and no other role.
    let gain = json!([{"kind":"activated","costs":[],"effects":[{"steps":[{"effect":"gain-life",
        "who":{"player":"you"},"amount":{"amount":"fixed","value":1}}]}]}]);
    let you = |role: &str| {
        reference_block(
            "/effects/0/steps/0/who",
            json!({"ref":"controller","role":role}),
        )
        .references(&gain)
    };
    assert_eq!(code(you("ability-controller")), None);
    assert_eq!(
        code(you("entering-controller")),
        Some("ref:controller:entering-controller:activated".into())
    );
    // CR 301.5f, 303.4m: no row restricts the host to a block kind or a
    // word; the block account proves which mention a pronoun names.
    let attached = reference_block("/effect/what", json!({"ref":"attached-to"}))
        .references(&pump(json!({"ref":"it"})));
    assert_eq!(code(attached), None);
    // CR 201.5: "this" is the source, never a target.
    let this = |resolved: Value| {
        reference_block("/effect/what", resolved)
            .references(&pump(json!({"ref":"this","noun":"creature"})))
    };
    assert_eq!(code(this(json!({"ref":"source"}))), None);
    assert_eq!(
        code(this(json!({"ref":"target","slot":0}))),
        Some("ref:target:static".into())
    );
}

/// Two blocks; only the second carries `entry` at its path.
fn second_block_ref(entry: Value) -> resolution::Resolution {
    let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
        "blocks":[{"refs":[],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}},
            {"refs":[entry],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
    resolution::Resolution::proved(serde_json::from_value(card).unwrap())
}

#[test]
fn chosen_color_mana_reads_only_an_as_enters_color_choice() {
    // CR 607.2d, 614.12a: "the chosen color" links to the as-enters choice.
    let producer = |effect: Value, category: &str| {
        json!([{"kind":"static","effect":{"static":effect,"what":{"ref":"this","noun":"artifact"},
            "effects":[{"steps":[{"effect":"choose-value","who":{"player":"you"},"category":category}]}]}},
            {"kind":"activated","costs":[{"cost":"tap-self"}],"effects":[{"steps":[{"effect":"add-mana",
                "who":{"player":"you"},"mana":{"mana":"chosen-color","amount":{"amount":"fixed","value":1},
                "choice":{"choice":"chosen-value","category":"color","which":"chosen"}}}]}]}])
    };
    let link = |step: &str| {
        second_block_ref(json!({"path":"/effects/0/steps/0/mana/choice",
            "ref":{"ref":"linked-result","block":0,"step":step,"role":"choice"}}))
    };
    let sol_grail = producer(json!("as-enters"), "color");
    assert!(
        link("/effect/effects/0/steps/0")
            .references(&sol_grail)
            .is_ok()
    );
    // Another step, another category, or a non-entry producer is not this link.
    let creature_type = producer(json!("as-enters"), "creature-type");
    for (step, abilities) in [
        ("/effect/effects/0/steps/1", &sol_grail),
        ("/effect/effects/0/steps/0", &creature_type),
    ] {
        assert!(
            matches!(link(step).references(abilities), Err(f) if f.path == "resolution"),
            "{step}"
        );
    }
    let mut activated = sol_grail.clone();
    activated[0] = json!({"kind":"activated","costs":[],"effects":[{"steps":[{"effect":"choose-value",
        "who":{"player":"you"},"category":"color"}]}]});
    assert!(matches!(
        link("/effects/0/steps/0").references(&activated),
        Err(f) if f.path == "resolution"
    ));
}

#[test]
fn two_target_players_of_an_exchange_are_announced_targets() {
    // CR 115.1: "two target players" are selections, never a computed player.
    let exchange = json!([{"kind":"spell","effects":[{"steps":[{"effect":"exchange-life-totals",
        "between":{"players":"two-target","selectionId":"line:0:5"}}]}]}]);
    let at = |resolved: Value| {
        reference_block("/effects/0/steps/0/between", resolved).references(&exchange)
    };
    assert!(at(json!({"ref":"target","slot":0})).is_ok());
    assert!(matches!(
        at(json!({"ref":"controller","role":"ability-controller"})),
        Err(f) if f.path == "resolution"
    ));
}

fn typed(abilities: Value) -> Vec<ast::Ability> {
    serde_json::from_value(abilities).unwrap()
}

#[test]
fn a_reference_addresses_a_typed_member_or_an_implicit_member_of_an_object() {
    // A filtered "each other player" loses life; the filter prints only `other`.
    let block = |filter: Value| {
        typed(
            json!([{"kind":"spell","effects":[{"steps":[{"effect":"lose-life",
            "who":{"player":"filtered","base":{"player":"each-player"},"filter":filter},
            "amount":{"amount":"x"}}]}]}]),
        )
    };
    let other = block(json!({"other":true}));
    let covers = |path: &str, abilities: &[ast::Ability]| {
        let failure = reference_block(path, json!({"ref":"source"}))
            .unaccounted_steps(abilities)
            .unwrap_err();
        // Steps are checked after references; a covered reference reaches them.
        failure.reason != format!("reference {path} does not cover the AST")
    };
    for path in [
        // A typed operand node, a string member, and an object holding one.
        "/effects/0/steps/0/who",
        "/effects/0/steps/0/who/base/player",
        "/effects/0/steps/0/who/base",
        // An unprinted payer of a printed step object.
        "/effects/0/steps/0/payer",
        // "Each other player": the filter's printed `other` exclusion.
        "/effects/0/steps/0/who/filter/other",
    ] {
        assert!(covers(path, &other), "{path}");
    }
    for path in [
        // Below a string, past the end of a list, and beside an absent member.
        "/effects/0/steps/0/who/player/role",
        "/effects/0/steps/1",
        "/effects/0/steps/0/who/filter/another/one",
    ] {
        assert!(!covers(path, &other), "{path}");
    }
    assert!(!covers(
        "/effects/0/steps/0/who/filter/other",
        &block(json!({}))
    ));
    // A list of strings is not an object: only its printed items exist.
    let excluding = typed(
        json!([{"kind":"spell","effects":[{"steps":[{"effect":"choose-value",
        "who":{"player":"you"},"category":"creature-type","excluding":["Human"]}]}]}]),
    );
    assert!(covers("/effects/0/steps/0/excluding/0", &excluding));
    for path in [
        "/effects/0/steps/0/excluding/1",
        "/effects/0/steps/0/excluding/bogus",
    ] {
        assert!(!covers(path, &excluding), "{path}");
    }
}

#[test]
fn every_printed_operand_needs_an_entry_and_the_first_missing_names_its_path() {
    // CR 608.2c: the operands are a player, a relation word and a reference.
    let abilities = typed(json!([{"kind":"spell","effects":[{"steps":[
        {"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}},
        {"effect":"destroy","what":{"ref":"target","filter":{"types":["creature"],"control":"opponent"},
            "count":{"amount":"fixed","value":1},"selectionId":"line:0:9"}}]}]}]));
    let missing = |paths: &[&str]| {
        let refs: Vec<Value> = paths
            .iter()
            .map(|path| json!({"path":path,"ref":{"ref":"source"}}))
            .collect();
        let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
            "blocks":[{"refs":refs,"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
        resolution::Resolution::proved(serde_json::from_value(card).unwrap())
            .referenced(&abilities)
            .err()
            .map(|f| f.reason)
    };
    let all = [
        "/effects/0/steps/0/who",
        "/effects/0/steps/1/what",
        "/effects/0/steps/1/what/filter/control",
    ];
    assert_eq!(missing(&all), None);
    for (index, path) in all.iter().enumerate() {
        let mut rest = all.to_vec();
        rest.remove(index);
        assert_eq!(
            missing(&rest),
            Some(format!("unresolved reference operand {path}"))
        );
    }
    // Archive order: a member before its descendants, list items by index.
    assert_eq!(
        missing(&[]),
        Some("unresolved reference operand /effects/0/steps/0/who".into())
    );
}

#[test]
fn only_an_unscoped_source_self_becomes_this_a_damage_source_included() {
    // CR 201.5: "this creature" is its own source.
    let pump = typed(
        json!([{"kind":"static","effect":{"static":"modify","what":{"ref":"self"},"modifiers":[]}}]),
    );
    let canonical = |entry: Value, abilities: &[ast::Ability]| {
        let card = json!({"artifactKind":"oracle-resolution","schemaVersion":1,"faces":[{"sourceFaceIndex":0,
            "blocks":[{"refs":[entry],"steps":[],"spans":{"certificate":{"bytes":0,"segments":[]}}}]}]});
        resolution::Resolution::proved(serde_json::from_value(card).unwrap())
            .canonical_blocks(abilities, "creature")
            .map(|blocks| serde_json::to_value(blocks).unwrap())
            .map_err(|f| (f.path, f.reason))
    };
    assert_eq!(
        canonical(json!({"path":"/effect/what","ref":{"ref":"source"}}), &pump),
        Ok(json!([{"kind":"static","effect":{"static":"modify",
            "what":{"ref":"this","noun":"creature"},"modifiers":[]}}]))
    );
    let unbound = Err(("/effect/what".into(), "ref:self:unbound_source".into()));
    for entry in [
        json!({"path":"/effect/what","ref":{"ref":"source"},"scope":"quoted"}),
        json!({"path":"/effect/what","ref":{"ref":"target","slot":0}}),
        json!({"path":"/effect/modifiers","ref":{"ref":"source"}}),
    ] {
        assert_eq!(canonical(entry, &pump), unbound);
    }
    // CR 120.3, 608.2h: a damage source's self is a source mention like
    // any other operand; without the account's entry it declines.
    let damage = |source: Value| {
        json!([{"kind":"spell","effects":[{"steps":[{"effect":"damage","source":source,
        "amount":{"amount":"fixed","value":3},"to":{"to":"player","ref":{"player":"you"}}}]}]}])
    };
    let damage_self = typed(damage(json!({"ref":"self"})));
    assert_eq!(
        canonical(
            json!({"path":"/effects/0/steps/0/source","ref":{"ref":"source"}}),
            &damage_self
        ),
        Ok(damage(json!({"ref":"this","noun":"creature"})))
    );
    assert_eq!(
        canonical(
            json!({"path":"/effects/0/steps/0/to/ref","ref":{"ref":"source"}}),
            &damage_self
        ),
        Err((
            "/effects/0/steps/0/source".into(),
            "ref:self:unbound_source".into()
        ))
    );
    // A pregame choice carrier has no typed `this`; it declines at its path.
    let pregame = typed(
        json!([{"kind":"static","effect":{"static":"commander-pregame-choice","what":{"ref":"self"},
        "who":{"player":"you"},"choice":{"category":"color"},"linked":{"static":"cda-colors",
        "what":{"ref":"self"},"operation":"set","colors":{"choice":"chosen-value","category":"color","which":"chosen"}}}}]),
    );
    assert_eq!(
        canonical(
            json!({"path":"/effect/what","ref":{"ref":"source"}}),
            &pregame
        ),
        Err(("/effect/what".into(), "ref:self:no_this_form".into()))
    );
}
