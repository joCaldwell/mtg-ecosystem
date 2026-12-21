//! Independent codec tests; these structural DTOs are not admitted game states.
use mtg_server::protocol::{
    CommandDecoder, JS_MAX_SAFE_INTEGER, StreamPage, check_safe_integers, command_schema,
    protocol_schema, stream_schema, submission_schema,
};
use serde_json::{Value, json};

fn envelope(response: Value) -> Value {
    json!({
        "protocol_version":2,
        "command_id":"0123456789abcdef0123456789abcdef",
        "expected_revision":"0",
        "command":{"kind":"decision","token":"viewer-local-token","answer":response}
    })
}
fn validator(schema: Value) -> jsonschema::Validator {
    jsonschema::draft7::options().build(&schema).unwrap()
}

#[test]
fn recursive_duplicates_and_unknown_unit_or_nested_response_fields_reject() {
    let decoder = CommandDecoder::new().unwrap();
    let base = envelope(json!({"answer":"pick","picks":[[0]]}));
    decoder.decode(&base.to_string()).unwrap();
    for path in [
        vec!["unreviewed"],
        vec!["command", "unreviewed"],
        vec!["command", "answer", "unreviewed"],
    ] {
        let mut value = base.clone();
        let mut object = &mut value;
        for component in &path[..path.len() - 1] {
            object = &mut object[*component];
        }
        object[path[path.len() - 1]] = json!({"seed":[1,2,3]});
        assert!(decoder.decode(&value.to_string()).is_err());
    }
    let duplicates = [
        base.to_string().replace(
            "\"protocol_version\":2",
            "\"protocol_version\":2,\"protocol_version\":2",
        ),
        base.to_string().replace(
            "\"answer\":\"pick\"",
            "\"answer\":\"order\",\"answer\":\"pick\"",
        ),
        envelope(json!({"answer":"pay","pay":{"step":"spend","unrestricted":{"W":"1"}}}))
            .to_string()
            .replace("\"W\":\"1\"", "\"W\":\"1\",\"W\":\"1\""),
    ];
    for value in duplicates {
        assert!(decoder.decode(&value).is_err(), "{value}");
    }
    let mut concede = base.clone();
    concede["command"] = json!({"kind":"concede"});
    decoder.decode(&concede.to_string()).unwrap();
    concede["command"]["token"] = json!("invented-chooser-authority");
    assert!(decoder.decode(&concede.to_string()).is_err());
}

fn page(number: u64, expiry: u64) -> StreamPage {
    serde_json::from_value(json!({
        "protocol_version":2,
        "entries":[{"cursor":u64::MAX.to_string(),"publication":{"kind":"view_replaced","observation":{
            "observation_version":mtg_core::formats::OBSERVATION_VERSION,
            "view":{
                "combat":[],"viewer":0,"active":0,"turn_owner":0,
                "turn":{"number":number,"step":"precombat_main","lands_played":0,"schedule":{"begun":[{"phase":"beginning","added":false},{"phase":"precombat_main","added":false}],"to_come":[]}},
                "live_turn_order":[0,1,2,3],"commanders":[],"priority":0,
                "players":[{"player":0,"status":"live","life":"-9007199254740992","mana":{"W":"9007199254740992"},"hand_count":0,"graveyard":[],"library_count":0}],
                "objects":[],"stack":[],
                "effects":[{"effect":"prevent_damage","kind":"combat","handle":"viewer-effect","origin":{"source":{"announced":"old-source","current":null},"oracle_id":"public-oracle","controller":0},"duration":{"duration":"end_of_turn","turn":expiry}}]
            },
            "decision":{"token":"viewer-token","player":0,"reason":{"reason":"priority"},"candidates":[{"candidate":"action","action":{"action":"pass"}}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0],"min":1,"max":1,"repeat":false}],"rules":[]}}
        }}}],
        "next":u64::MAX.to_string(),"has_more":false
    })).unwrap()
}

#[test]
fn public_numeric_schema_and_publication_guard_agree_at_the_js_safe_edge() {
    let validate = validator(serde_json::to_value(stream_schema()).unwrap());
    let safe = page(JS_MAX_SAFE_INTEGER, JS_MAX_SAFE_INTEGER);
    let value = serde_json::to_value(&safe).unwrap();
    check_safe_integers(&value).unwrap();
    assert!(validate.is_valid(&value));
    assert_eq!(value["next"], u64::MAX.to_string());
    assert_eq!(
        value["entries"][0]["publication"]["observation"]["view"]["turn"]["number"],
        JS_MAX_SAFE_INTEGER
    );
    for unsafe_page in [
        page(JS_MAX_SAFE_INTEGER + 1, 1),
        page(1, JS_MAX_SAFE_INTEGER + 1),
    ] {
        let value = serde_json::to_value(&unsafe_page).unwrap();
        assert!(check_safe_integers(&value).is_err());
        assert!(
            !validate.is_valid(&value),
            "schema admitted an unpublished unsafe integer"
        );
    }
}

fn walk(value: &Value, root: &Value) {
    match value {
        Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref") {
                let reference = reference.as_str().unwrap();
                assert!(
                    reference.starts_with("#/"),
                    "external schema reference: {reference}"
                );
                assert!(
                    root.pointer(&reference[1..]).is_some(),
                    "unresolved local reference: {reference}"
                );
            }
            assert!(!fields.contains_key("prefixItems"));
            for child in fields.values() {
                walk(child, root);
            }
        }
        Value::Array(children) => {
            for child in children {
                walk(child, root);
            }
        }
        _ => {}
    }
}

#[test]
fn exported_schemas_are_self_contained_draft7_public_contracts() {
    let unified = protocol_schema();
    assert_eq!(
        unified["$schema"],
        "http://json-schema.org/draft-07/schema#"
    );
    let defs = unified["$defs"].as_object().expect("unified $defs object");
    let roots = unified["roots"].as_object().expect("unified roots object");
    assert_eq!(roots.len(), 14);
    for (root_name, target) in roots {
        let reference = target
            .get("$ref")
            .and_then(Value::as_str)
            .expect("root ref");
        let name = reference
            .strip_prefix("#/$defs/")
            .expect("root ref into $defs");
        assert!(
            defs.contains_key(name),
            "root {root_name} references missing $defs/{name}"
        );
    }
    walk(&unified, &unified);
    for schema in [
        unified,
        serde_json::to_value(command_schema()).unwrap(),
        serde_json::to_value(stream_schema()).unwrap(),
        serde_json::to_value(submission_schema()).unwrap(),
    ] {
        assert_eq!(schema["$schema"], "http://json-schema.org/draft-07/schema#");
        walk(&schema, &schema);
        let text = schema.to_string();
        for private in [
            "profile_digest",
            "Snapshot",
            "ValidatedResponse",
            "ObjectId",
            "Prepared",
            "ReplayJournal",
            "random_seed",
            "seat_random",
        ] {
            assert!(
                !text.contains(private),
                "private transport type leaked: {private}"
            );
        }
    }
}

fn page_with_commander_history() -> Value {
    let mut value = serde_json::to_value(page(1, 1)).unwrap();
    value["entries"][0]["publication"]["observation"]["view"]["commanders"] = json!([{
        "designation":"public-commander-seat-2", "oracle_id":"public-oracle", "next_tax":"4",
        "history":{"owner":2,"color_identity":["W"],
            "command_casts":{"0":"0","1":"1","2":"2","3":"3"},
            "combat_damage":{"0":"0","1":"2","2":"20","3":"21"}}
    }]);
    value
}

#[test]
fn nonempty_commander_maps_roundtrip_publication_store_and_exact_framed_ipc() {
    use mtg_server::{
        ipc::{self, ReplyFrame, WorkerReply},
        protocol::{Counter, Publication, StreamEntry},
        store::{CommitResult, MatchStore, Transition},
        views::Encoded,
    };
    let original = page_with_commander_history();
    let from_value: StreamPage = serde_json::from_value(original.clone()).unwrap();
    let from_text: StreamPage = serde_json::from_str(&original.to_string()).unwrap();
    assert_eq!(serde_json::to_value(&from_value).unwrap(), original);
    assert_eq!(from_value, from_text);
    let publication = original["entries"][0]["publication"].clone();
    let typed: Publication = mtg_server::codec::exact(&publication.to_string()).unwrap();
    assert_eq!(serde_json::to_value(&typed).unwrap(), publication);

    let directory = std::env::temp_dir().join(format!(
        "mtg-page-history-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(!directory.exists());
    let mut store = MatchStore::open(
        &directory,
        &json!({"structural_codec_fixture":1}),
        &"0".repeat(64),
    )
    .unwrap();
    let mut publications: [Vec<Encoded>; 4] = std::array::from_fn(|_| vec![]);
    publications[0].push(Encoded::of(&typed).unwrap());
    let transition = Transition {
        expected: store.head().unwrap(),
        next_boundary: 1,
        state_sha256: Some("1".repeat(64)),
        record: json!({"structural_codec_fixture":1}),
        command: None,
        publications,
        execution_updates: vec![],
    };
    assert!(matches!(
        store.commit(store.generation(), transition).unwrap(),
        CommitResult::Committed(_)
    ));
    let (next, entries) = store.latest_entries(0).unwrap();
    let stored = StreamPage {
        protocol_version: 2,
        entries,
        next: Counter::new(next),
        has_more: false,
    };
    let expected = StreamPage {
        protocol_version: 2,
        entries: vec![StreamEntry {
            cursor: Counter::new(1),
            publication: typed,
        }],
        next: Counter::new(1),
        has_more: false,
    };
    assert_eq!(stored, expected);
    let reply = ReplyFrame {
        ipc_version: ipc::IPC_VERSION,
        request_id: 7,
        reply: WorkerReply::Page {
            entries: 1,
            page: ipc::RawJson::new(serde_json::to_string(&stored).unwrap()).unwrap(),
        },
    };
    let framed = ipc::encode(&reply).unwrap();
    assert_eq!(ipc::decode_reply(&framed[4..]).unwrap(), reply);
    drop(store);
    std::fs::remove_dir_all(directory).unwrap();
    assert!(
        serde_json::from_value::<mtg_core::PlayerId>(json!("2")).is_err(),
        "fixing map keys must not broaden scalar PlayerId wire values"
    );
}

#[test]
fn five_shape_answers_and_permitted_decisions_decode_strictly() {
    let decoder = CommandDecoder::new().unwrap();
    for answer in [
        json!({"answer":"pick","picks":[[0]]}),
        json!({"answer":"order","order":[1,0]}),
        json!({"answer":"distribute","amounts":["2","0"]}),
        json!({"answer":"number","value":"9007199254740993"}),
        json!({"answer":"pay","pay":{"step":"activate","source":2}}),
        json!({"answer":"pay","pay":{"step":"spend_restricted","unrestricted":{},"restricted":[{"color":"W","amount":"1","restriction":{"permit":[{"purchase":"spell","filter":[{"atom":"counters","cmp":"at_least","value":"1"}]}]}}]}}),
    ] {
        let encoded = envelope(answer.clone()).to_string();
        decoder.decode(&encoded).unwrap();
        let unified = protocol_schema();
        let command_validator = validator(json!({
            "$schema": unified["$schema"],
            "$defs": unified["$defs"],
            "$ref": unified["roots"]["command"]["$ref"],
        }));
        assert!(command_validator.is_valid(&envelope(answer.clone())));
        let mut extra = answer;
        extra["unknown"] = json!(true);
        assert!(decoder.decode(&envelope(extra).to_string()).is_err());
    }
    let validate = validator(serde_json::to_value(stream_schema()).unwrap());
    let mut decision = json!({"token":"t","player":0,"reason":{"reason":"priority"},"candidates":[{"candidate":"action","action":{"action":"pass"}}],"shape":{"shape":"pick","slots":[{"role":{"role":"choice"},"subject":null,"allowed":[0],"min":1,"max":1,"repeat":false}],"rules":[]}});
    let typed: mtg_core::Decision<mtg_core::Viewer> =
        mtg_server::codec::exact(&decision.to_string()).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), decision);
    let mut stream = serde_json::to_value(page(1, 1)).unwrap();
    stream["entries"][0]["publication"]["observation"]["decision"] = decision.clone();
    assert!(validate.is_valid(&stream));
    decision["ignored"] = json!(true);
    assert!(
        mtg_server::codec::exact::<mtg_core::Decision<mtg_core::Viewer>>(&decision.to_string())
            .is_err()
    );
    stream["entries"][0]["publication"]["observation"]["decision"] = decision;
    assert!(!validate.is_valid(&stream));
}

/// CR 603.3d, 601.2c: a triggered ability can offer a target slot with no candidates.
#[test]
fn fallback_declines_an_empty_optional_target() {
    use mtg_contracts::{TargetDomain, TargetSpec};
    use mtg_core::{Answer, Reason, Shape, SlotRole};
    use mtg_server::{
        policy::{PolicyInput, fallback},
        protocol::Publication,
    };
    let mut stream = page(1, 1);
    let Publication::ViewReplaced { observation, .. } = &mut stream.entries[0].publication else {
        unreachable!()
    };
    let d = observation.decision.as_mut().unwrap();
    let mut spec = TargetSpec::new(0, "target", TargetDomain::ControlledBattlefieldPermanent);
    spec.announcement.optional = true;
    d.reason = Reason::Targets { specs: vec![spec] };
    d.candidates.clear();
    let Shape::Pick { slots, .. } = &mut d.shape else {
        unreachable!()
    };
    slots[0].role = SlotRole::Target { spec: 0 };
    slots[0].allowed.clear();
    slots[0].min = 0;
    slots[0].max = 0;
    let input = PolicyInput {
        seat: 0,
        observation,
        seed: 0,
        deadline: std::time::Instant::now(),
    };
    let picks = vec![vec![]];
    assert_eq!(fallback(&input).unwrap(), Answer::Pick { picks });
}
