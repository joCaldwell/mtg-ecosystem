use super::*;

fn fixture() -> Game {
    Game::new(FixtureCatalog::Base.admit(ScenarioConfig::combat_game()))
}
fn base_view() -> PermittedView {
    let game = fixture();
    let mut view = game.state.knowledge.visibility[0]
        .last_view
        .as_ref()
        .unwrap()
        .to_public();
    let object = view
        .objects
        .iter()
        .find(|object| {
            object.owner == PlayerId(0)
                && object
                    .characteristics
                    .as_ref()
                    .is_some_and(|c| c.kind == CardKind::Creature)
        })
        .unwrap()
        .clone();
    // Add populated public rows to the serialization-only fixture.
    let target = VisibleTarget {
        announced: object.handle.clone(),
        current: Some(object.handle.clone()),
    };
    view.effects.push(VisibleEffect::Continuous {
        handle: EffectHandle("v0-effect-1".into()),
        origin: VisibleEffectSource {
            source: target.clone(),
            oracle_id: object.oracle_id.clone(),
            controller: object.controller,
        },
        targets: vec![target],
        changes: vec![ResolvedChange::PowerToughness {
            deltas: vec![VisiblePtDelta {
                power: 1.into(),
                toughness: 1.into(),
            }],
        }],
        duration: VisibleDuration::EndOfTurn { turn: 1 },
    });
    view.commanders.push(VisibleCommander {
        designation: "cache-test-commander".into(),
        oracle_id: object.oracle_id.clone(),
        history: CommanderHistory {
            owner: object.owner,
            color_identity: vec![],
            command_casts: BTreeMap::new(),
            combat_damage: BTreeMap::new(),
        },
    });
    view.objects = vec![object];
    view
}
fn check_views(views: &[PermittedView]) {
    let original = views.to_vec();
    let mut stored = stored_history::StoredHistory::default();
    for view in views {
        stored.push_public(view.clone());
    }
    let mut segmented = vec![b'['];
    for (index, view) in stored.iter().enumerate() {
        if index != 0 {
            segmented.push(b',');
        }
        view.write_canonical(&mut segmented).unwrap();
    }
    segmented.push(b']');
    assert_eq!(segmented, canonical(&views).unwrap().as_bytes());
    let mut previous = ObjectBytes::new();
    let mut bytes = vec![];
    raw(&mut bytes, b"[").unwrap();
    for (index, view) in views.iter().enumerate() {
        if index != 0 {
            raw(&mut bytes, b",").unwrap();
        }
        write_view(&mut bytes, view, &mut previous).unwrap();
        assert!(previous.len() <= view.objects.len());
        assert!(
            previous
                .keys()
                .all(|key| view.objects.iter().any(|object| &object.handle.0 == key))
        );
    }
    raw(&mut bytes, b"]").unwrap();
    assert_eq!(bytes, canonical(&views).unwrap().as_bytes());
    assert_eq!(sha256(&bytes), digest(&views).unwrap());
    assert_eq!(views, original);
}
#[test]
fn every_object_field_change_invalidates_only_exact_equal_row_bytes() {
    type Mutation = fn(&mut VisibleObject);
    let mutations: [(&str, Mutation); 19] = [
        ("marked damage", |o| o.marked_damage = (-123456789).into()),
        ("attack ready", |o| o.attack_ready = !o.attack_ready),
        ("handle", |o| o.handle.0 = "v0-雪\u{0}\"\\o".into()),
        ("oracle", |o| o.oracle_id = "oracle\n\u{0}é🦀".into()),
        ("owner", |o| o.owner = PlayerId(3)),
        ("controller", |o| o.controller = PlayerId(2)),
        ("zone", |o| o.zone = Zone::Library { owner: PlayerId(3) }),
        ("tap", |o| o.tapped = !o.tapped),
        ("nullable characteristics", |o| o.characteristics = None),
        ("kind", |o| {
            o.characteristics.as_mut().unwrap().kind = CardKind::Land
        }),
        ("subtypes", |o| {
            o.characteristics
                .as_mut()
                .unwrap()
                .subtypes
                .push("雪\u{0}\n".into())
        }),
        ("basic", |o| {
            let c = o.characteristics.as_mut().unwrap();
            c.basic = !c.basic
        }),
        ("legendary", |o| {
            let c = o.characteristics.as_mut().unwrap();
            c.legendary = !c.legendary
        }),
        ("mana generic", |o| {
            o.characteristics.as_mut().unwrap().mana_cost.generic = 999.into()
        }),
        ("mana colors", |o| {
            o.characteristics.as_mut().unwrap().mana_cost.colored = vec![Color::R, Color::B]
        }),
        ("colors", |o| {
            o.characteristics.as_mut().unwrap().colors = vec![Color::R]
        }),
        ("color identity", |o| {
            o.characteristics.as_mut().unwrap().color_identity = vec![Color::U]
        }),
        ("power nullable", |o| {
            o.characteristics.as_mut().unwrap().power = None
        }),
        ("toughness nullable", |o| {
            o.characteristics.as_mut().unwrap().toughness = None
        }),
    ];
    let base = base_view();
    assert!(!base.effects.is_empty());
    for (name, mutate) in mutations {
        let mut changed = base.clone();
        mutate(&mut changed.objects[0]);
        assert_ne!(changed, base, "mutation {name}");
        check_views(&[
            base.clone(),
            base.clone(),
            changed.clone(),
            changed,
            base.clone(),
        ]);
    }
    let mut changed = base.clone();
    changed.objects[0].characteristics.as_mut().unwrap().power = Some((-999).into());
    changed.objects[0]
        .characteristics
        .as_mut()
        .unwrap()
        .toughness = Some(1234567.into());
    check_views(&[base.clone(), changed, base]);
}

#[test]
fn memoized_complete_views_preserve_every_field_through_fork_mutation_and_old_reference() {
    // Serialization-domain fixtures, not admitted game histories: populate all
    // optional fields, then mutate each root field independently after warming.
    let mut value = serde_json::to_value(base_view()).unwrap();
    value["setup"] = serde_json::json!({"round":2,"phase":"declare","players":[{"player":0,"kept":false,"mulligans_taken":2}]});
    value["effects"] = serde_json::json!([{"effect":"prevent_damage","kind":"combat","handle":"雪\\e","origin":{"source":{"announced":"a","current":null},"oracle_id":"oracle\n雪","controller":0},"duration":{"duration":"end_of_turn","turn":9}}]);
    value["combat"] =
        serde_json::json!([{"attacker":"a","defender":1,"blocked":true,"blockers":["b"]}]);
    value["commanders"] = serde_json::json!([{"designation":"c","oracle_id":"oracle","history":{"owner":0,"color_identity":["W"],"command_casts":{"0":"2"},"combat_damage":{"1":"21"}}}]);
    value["stack"] = serde_json::json!([{"handle":"s","spell":"a","ability":null,"controller":0,"cast_complete":true,"targets":[{"announced":"old","current":null}],"entity_targets":[{"entity":"player","player":2}],"stack_targets":[{"announced":"s2","current":null}],"player_targets":[3]}]);
    value["active"] = 0.into();
    value["priority"] = 0.into();
    let rich: PermittedView = serde_json::from_value(value.clone()).unwrap();
    let alternatives = [
        ("setup", serde_json::Value::Null),
        ("effects", serde_json::json!([])),
        ("combat", serde_json::json!([])),
        ("viewer", serde_json::json!(3)),
        ("active", serde_json::Value::Null),
        ("turn_owner", serde_json::json!(3)),
        (
            "turn",
            serde_json::json!({
                "number": 999,
                "step": "cleanup",
                "lands_played": 1,
                "schedule": {"begun": [{"phase": "beginning", "added": false}], "to_come": ["combat"]},
            }),
        ),
        ("live_turn_order", serde_json::json!([])),
        ("commanders", serde_json::json!([])),
        ("priority", serde_json::Value::Null),
        ("players", serde_json::json!([])),
        ("objects", serde_json::json!([])),
        ("stack", serde_json::json!([])),
    ];
    let fields = value
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect::<BTreeSet<_>>();
    assert_eq!(
        fields,
        alternatives
            .iter()
            .map(|(key, _)| key.to_string())
            .collect(),
        "new View fields need an explicit mutation case"
    );
    let mut game = fixture();
    game.state.knowledge.visibility[0].last_view = Some(rich.clone().into());
    let original_sha = game.state_digest().unwrap();
    let mut original_bytes = vec![];
    game.state.knowledge.visibility[0]
        .last_view
        .as_ref()
        .unwrap()
        .write_canonical(&mut original_bytes)
        .unwrap();
    for (field, replacement) in alternatives {
        let mut altered = value.clone();
        altered[field] = replacement;
        let changed: PermittedView = serde_json::from_value(altered).unwrap();
        assert_ne!(rich, changed, "mutation {field} is ineffective");
        let mut branch = game.fork();
        branch.state.knowledge.visibility[0].last_view = Some(changed.clone().into());
        check_views(&[rich.clone(), changed]); // Frozen former typed-object encoder.
        let expected = canonical(&branch.state).unwrap();
        let mut actual = vec![];
        write_state(&branch.state, &mut actual).unwrap();
        assert_eq!(actual, expected.as_bytes(), "field {field}");
        assert_eq!(
            branch.state_digest().unwrap(),
            sha256(expected.as_bytes()),
            "field {field}"
        );
        assert_ne!(
            branch.state_digest().unwrap(),
            original_sha,
            "field {field}"
        );
        assert_eq!(game.state_digest().unwrap(), original_sha);
        let mut parent_bytes = vec![];
        game.state.knowledge.visibility[0]
            .last_view
            .as_ref()
            .unwrap()
            .write_canonical(&mut parent_bytes)
            .unwrap();
        assert_eq!(parent_bytes, original_bytes);
        // Rewarm then mutate the already-unique entry again.
        branch.state.knowledge.visibility[0].last_view = Some(rich.clone().into());
        assert_eq!(branch.state_digest().unwrap(), original_sha);
    }
}
