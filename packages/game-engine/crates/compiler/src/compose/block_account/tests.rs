use super::tree::Chosen;
use super::*;
use crate::compose::tests::card_fixture as fx;
use serde_json::{Value, json};

const ATT: &str = fx!("045a9d3d-c20d-427f-a77b-0bffc6f55526");
const CLERIC: &str = fx!("0146f430-da82-48d3-a576-c2b05101797f");
const OOZE: &str = fx!("1ff25f67-36a7-4cfa-a2b1-2135b5b6fb67");

fn j(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}
fn ab(raw: &str, i: usize) -> Value {
    j(raw)["faces"][0]["result"]["abilities"][i].clone()
}
fn starts(t: &Tree<'_>) -> BTreeMap<String, Option<usize>> {
    t.objects
        .iter()
        .enumerate()
        .map(|(i, o)| (o.path.clone(), Some(i)))
        .collect()
}
fn run_refs(v: Value, perm: bool) -> Result<Vec<Value>, String> {
    let typed = ast::decode_ability_value(v).unwrap();
    let t = Tree::new(&typed, None);
    let rs = refs(
        &AbilityPaths::new(&typed),
        &t,
        &starts(&t),
        perm,
        false,
        false,
        true,
        &[],
        &[],
        None,
    )
    .map_err(|Decline(r)| r)?;
    Ok(rs
        .into_iter()
        .map(|e| serde_json::to_value(e).unwrap())
        .collect())
}
fn has_ref(v: Value, perm: bool, needle: &str) {
    assert!(run_refs(v, perm).unwrap().contains(&j(needle)));
}
fn err_ref(v: Value, perm: bool, exp: &str) {
    assert!(run_refs(v, perm).unwrap_err() == exp);
}
fn admit(v: Value) -> Option<String> {
    let a = ast::decode_ability_value(v).unwrap();
    unadmitted(&Tree::new(&a, None)).err().map(|Decline(r)| r)
}
#[test]
fn helpers_printed_blocks_and_reference_families() {
    for (s, exp) in [("“Add six ", 6), ("stone ", 1), ("mana_six ", 1)] {
        assert!(symbol_factor(s).unwrap() == exp);
    }
    assert!(symbol_factor("ésix ").is_err());
    for row in [
        "/effects/1/steps/2/steps/0/what|/effects/1/steps/2/steps/0",
        "/effects/1/steps/2x|/effects/1/steps/2",
        "/effects/1/condition|",
        "/trigger/what|",
    ] {
        let (p, exp) = row.split_once('|').unwrap();
        assert!(step_of(p) == (!exp.is_empty()).then_some(exp));
    }
    for row in [
        "1|/effects/0/steps/1|/effects/1/steps/0/what",
        "1|/effects/0/steps/1|/effects/0/steps/1/what",
        "0|/effects/0/steps/1|/effects/0/steps/0/what",
        "0|/effects/0/steps/0|/trigger/what",
    ] {
        let p: Vec<_> = row.split('|').collect();
        assert!(after(p[1], p[2]) == (p[0] == "1"));
    }
    assert!(permanent("Artifact Creature — Golem") && permanent("Battle — Siege"));
    assert!(!permanent("Kindred Instant — Elf") && !permanent("Legendary Sorcery"));
    let m0 = "/modes/options/0/effects/0/steps/0";
    assert!(in_scope(m0, "/modes/options/0/effects/1/steps/0/what"));
    assert!(!in_scope(m0, "/modes/options/1/effects/0/steps/0/what"));
    assert!(in_scope(
        "/effects/0/steps/0",
        "/modes/options/1/effects/0/steps/0/what"
    ));
    assert!(in_quoted(
        "/effect/modifiers/0/abilities/0/ability/effect/what"
    ));
    assert!(!in_quoted("/effect/abilities/0/abilityless"));
    assert!(!in_quoted(
        "/effect/modifiers/0/abilities/0/keyword/from/0/what"
    ));

    // These digests pin the original binder-retirement golden values.
    let golden = j(include_str!(
        "../../../../../tests/fixtures/proved-account-digests.json"
    ));
    let check_account = |kind: &str, raw: &str, actual: &Value| {
        let row = j(raw);
        let id = row["oracleIdentity"].as_str().unwrap();
        assert_eq!(
            mtg_contracts::digest(actual).unwrap(),
            golden[kind][id].as_str().unwrap(),
            "{kind} account for {id}"
        );
    };
    for raw in [
        ATT,
        CLERIC,
        fx!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb"),
        OOZE,
    ] {
        let ability = ab(raw, 0);
        assert!(admit(ability.clone()).is_none());
        let typed = ast::decode_ability_value(ability).unwrap();
        let tree = Tree::new(&typed, None);
        let row = j(raw);
        let text = row["faces"][0]["result"]["lines"][0]["text"]
            .as_str()
            .unwrap();
        let refs = refs(
            &AbilityPaths::new(&typed),
            &tree,
            &starts(&tree),
            true,
            false,
            false,
            true,
            &[],
            &[],
            None,
        )
        .unwrap();
        let steps = resolution::step_entries(&typed).unwrap();
        let spans = spans(&typed, &SpanFields::new(&typed), text).unwrap();
        check_account(
            "blocks",
            raw,
            &json!({"refs": refs, "steps": steps, "spans": spans}),
        );
    }

    for raw in [
        fx!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330"), // attached-to
        fx!("038c0165-32b6-4e81-8180-604b49905207"), // announced-x
        fx!("086b2564-9114-4ba2-94fd-b490f98f38a7"), // bound-var
        fx!("42fb1a1c-ab3d-4cdc-a6ff-a591f7481583"), // enters
        fx!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9"), // attacks
        fx!("5f4ff27f-ebc1-4a86-8b0b-eeea470a25fb"), // dies
        fx!("e5cc1492-c9cc-48f0-8c11-02ead883675c"), // becomes-blocked
        fx!("f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01"), // remainder
        fx!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f"), // objects
        fx!("0396ef40-3774-4684-9971-160aaccf6ac6"), // linked
        fx!("3db1ac09-e35a-4f50-97c4-f65dbc28daef"), // owner
    ] {
        let (result, trace) = crate::reference_trace::traced_record(|| {
            crate::compile_frozen_witness(crate::tests::CURRENT, raw)
        });
        assert!(
            matches!(result, crate::CompileResult::Lowered { .. }),
            "{result:?}"
        );
        check_account("faces", raw, &trace.proved_account.unwrap()["faces"]);
    }
}

#[test]
fn admission_decisions_scalar_evidence_and_quantity_refs() {
    let dr = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#;
    let opt = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1},"optional":true}"#;
    let dec = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1},"optional":true,"decidedBy":{"player":"each-opponent"}}"#;
    let sac = r#"{"effect":"sacrifice","who":{"player":"you"},"what":{"ref":"filter","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}}"#;
    let esac = sac.replace("\"you\"", "\"each-player\"");
    let yd = format!(r#"{{"steps":[{dr}],"condition":{{"condition":"you-do"}}}}"#);
    let yn = yd.replace("you-do", "you-dont");

    for row in [
        r#"{"kind":"spell","effects":[{"steps":[$D]}]}|"#,
        r#"{"kind":"activated","costs":[{"cost":"tap-self"}],"effects":[{"steps":[$D]}]}|"#,
        r#"{"kind":"activated","costs":[{"cost":"untap-self"}],"effects":[{"steps":[$D]}]}|vocabulary:cost=untap-self"#,
        r#"{"kind":"spell","effects":[{"steps":[$D],"condition":{"condition":"you-do"},"otherwise":{"on":"condition-false","steps":[$D]}}]}|"#,
        r#"{"kind":"keywords","keywords":[{"keyword":"kicker","cost":[{"cost":"mana","symbols":["1"]}]}]}|"#,
        r#"{"kind":"keywords","keywords":[{"keyword":"kicker","cost":[{"cost":"mana","symbols":["1"]}],"additionalCosts":[[{"cost":"mana","symbols":["2"]}]]}]}|keyword:additional-costs"#,
    ] {
        let (raw, exp) = row.split_once('|').unwrap();
        let got = admit(j(&raw.replace("$D", dr)));
        assert!(got.as_deref() == (!exp.is_empty()).then_some(exp));
    }
    let dest = |own| json!({"kind":"spell","effects":[{"steps":[{"effect":"destroy","what":{"ref":"each","filter":{"types":["creature"],"own":own}}}]}]});
    assert!(run_refs(dest("you"), false).is_ok());
    err_ref(dest("opponent"), false, "relation:own=opponent");

    for row in [
        r#"1|[{"steps":[$O]},$Y]"#,
        r#"1|[{"steps":[$O]},$N]"#,
        r#"1|[{"steps":[$S]},$Y]"#,
        r#"0|[$Y]"#,
        r#"0|[{"steps":[$O,$O]},$Y]"#,
        r#"0|[{"steps":[$D]},$Y]"#,
        r#"0|[{"steps":[$C]},$Y]"#,
        r#"0|[{"steps":[$S]},$N]"#,
        r#"0|[{"steps":[$E]},$Y]"#,
    ] {
        let (ok, s) = row.split_once('|').unwrap();
        let effs = s
            .replace("$D", dr)
            .replace("$O", opt)
            .replace("$C", dec)
            .replace("$S", sac)
            .replace("$E", &esac)
            .replace("$Y", &yd)
            .replace("$N", &yn);
        let a = ast::decode_ability_value(j(&format!(r#"{{"kind":"spell","effects":{effs}}}"#)))
            .unwrap();
        assert!(decisions_linked(&AbilityPaths::new(&a)) == (ok == "1"));
    }

    let face =
        |r| ast::decode_abilities_value(j(r)["faces"][0]["result"]["abilities"].clone()).unwrap();
    let grail = face(fx!("0396ef40-3774-4684-9971-160aaccf6ac6"));
    let terr = face(fx!("584b15f2-6ae9-413a-8b8d-9244dbea4878"));
    assert!(entry_choices(&grail)[0].category == "color");
    assert!(entry_choices(&terr)[0].category == "creature-type");
    assert!(
        ScalarEvidence::new(&grail[1])
            .named
            .get("/effects/0/steps/0/mana/choice")
            == Some(&Chosen::Value(Some("color")))
    );
    assert!(
        ScalarEvidence::new(&terr[2])
            .named
            .get("/effects/0/steps/0/restriction/uses/0/filter/chosenType")
            == Some(&Chosen::Type)
    );
    assert!(names_choice(Chosen::Type, "creature-type") && !names_choice(Chosen::Type, "color"));
    assert!(
        names_choice(Chosen::Value(Some("color")), "color")
            && !names_choice(Chosen::Value(None), "color")
    );

    let chg = face(fx!("17e905ca-c0bd-473d-95a7-e180ba5fea43"));
    let red = face(fx!("1cf27d78-d6ae-4fa2-9c8d-c277913f821c"));
    let cx: Vec<_> = ScalarEvidence::new(&chg[1]).x_symbols.into_iter().collect();
    let rx: Vec<_> = ScalarEvidence::new(&red[1]).x_symbols.into_iter().collect();
    assert!(cx == ["/costs/0"] && !rx.is_empty() && rx.iter().all(|p| !p.starts_with("/costs/")));

    let dies = |s: &str| {
        let raw = format!(
            r#"{{"kind":"triggered","trigger":{{"trigger":"dies","what":{{"ref":"this","noun":"creature"}}}},"effects":[{{"steps":[{s}]}}]}}"#
        );
        ast::decode_ability_value(j(&raw)).unwrap()
    };
    let plain = dies("");
    assert!(
        AbilityPaths::new(&plain)
            .trigger("/trigger")
            .is_some_and(object_evidence::departure)
    );
    assert!(!object_evidence::moves_source(
        &AbilityPaths::new(&plain),
        true
    ));
    for st in [
        r#"{"effect":"create-delayed-trigger","trigger":{"trigger":"dies","what":{"ref":"self"}},"effects":[],"occurrence":"next","targets":"delayed-ability"}"#,
        r#"{"effect":"optional-group","who":{"player":"you"},"steps":[{"effect":"exile","what":{"ref":"self"}}]}"#,
    ] {
        assert!(object_evidence::moves_source(
            &AbilityPaths::new(&dies(st)),
            true
        ));
    }

    let mut unable = j(
        r#"{"kind":"triggered","trigger":{"trigger":"enters","what":{"ref":"this","noun":"creature"}},"effects":[{"steps":[{"effect":"discard","who":{"player":"each-opponent"},"what":{"ref":"filter","filter":{"cls":"card"},"count":{"amount":"fixed","value":1}}}]},{"steps":[{"effect":"for-each","each":{"player":"filtered","base":{"player":"each-opponent"},"filter":{"precedingAction":"unable"}},"effects":[{"steps":[{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}]}],"processing":"instruction-wise"}]}]}"#,
    );
    has_ref(
        unable.clone(),
        true,
        r#"{"path":"/effects/1/steps/0/each","ref":{"ref":"step-result","step":"/effects/0/steps/0","role":"player"}}"#,
    );
    let orig = unable["effects"][0]["steps"][0].clone();
    unable["effects"][0]["steps"][0] = json!({"effect":"self-replacement","original":orig,"condition":{"condition":"control","who":{"player":"you"},"what":{"ref":"filter","filter":{"types":["artifact"]},"count":{"amount":"fixed","value":1}}},"instead":[j(dr)],"targetPolicy":"retain-original"});
    err_ref(unable, true, "player_result:replacement_substitutes_action");
    has_ref(
        ab(fx!("95803a5a-9f98-4764-b6bd-6cf4cdcb740b"), 0),
        true,
        r#"{"path":"/effect/multiplier/of/controlledBy/of","ref":{"ref":"bound-var","id":"/effect/scope/spells"}}"#,
    );

    let disc = r#"{"effect":"discard","who":{"player":"you"},"what":{"ref":"all","filter":{"cls":"card","zone":{"zone":"hand","owner":"your"}}}}"#;
    let dtm = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}}"#;
    let gain =
        r#"{"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#;
    let each = disc.replace("\"you\"", "\"each-player\"");
    has_ref(
        j(&format!(
            r#"{{"kind":"spell","effects":[{{"steps":[{disc},{dtm}]}}]}}"#
        )),
        false,
        r#"{"path":"/effects/0/steps/1/amount","ref":{"ref":"step-result","step":"/effects/0/steps/0","role":"quantity"}}"#,
    );
    for row in [
        r#"{"kind":"spell","effects":[{"steps":[$E,$T]}]}|amount:quantity:per-member"#,
        r#"{"kind":"spell","effects":[{"steps":[$G,$T]}]}|amount:quantity:unsupported-producer"#,
        r#"{"kind":"spell","effects":[{"steps":[{"effect":"modal","count":{"exactly":1},"options":[{"effects":[{"steps":[$D]}]},{"effects":[{"steps":[$T]}]}]}]}]}|amount:quantity:unproved"#,
        // CR 614.15: "they" is the replaced "each opponent", not the damaged player.
        r#"{"kind":"triggered","trigger":{"trigger":"deals-damage","what":{"ref":"this","noun":"creature"},"combat":true,"to":{"player":"an-opponent"}},"effects":[{"steps":[{"effect":"self-replacement","original":{"sequence":[{"steps":[{"effect":"discard","who":{"player":"each-opponent"},"what":{"ref":"filter","filter":{"cls":"card"},"count":{"amount":"fixed","value":1}}},{"effect":"lose-life","who":{"player":"each-opponent"},"amount":{"amount":"fixed","value":1}}]}]},"condition":{"condition":"designation","who":{"player":"you"},"designation":"monarch"},"instead":[{"effect":"discard","who":{"player":"they"},"what":{"ref":"filter","filter":{"cls":"card"},"count":{"amount":"fixed","value":2}}},{"effect":"lose-life","who":{"player":"they"},"amount":{"amount":"fixed","value":2}}],"targetPolicy":"retain-original"}]}]}|ref:evaluated"#,
        // CR 614.15: not the milled card, so not the exiled target either.
        r#"{"kind":"spell","effects":[{"steps":[{"effect":"exile","what":{"ref":"target","filter":{"cls":"card","zone":{"zone":"graveyard"}},"selectionId":"line:0:0","count":{"amount":"fixed","value":1}}},{"effect":"self-replacement","original":{"effect":"mill","who":{"player":"you"},"amount":{"amount":"fixed","value":1}},"condition":{"condition":"count","of":{"cls":"card","zone":{"zone":"graveyard","owner":"your"}},"comparison":{"op":"ge","value":{"amount":"fixed","value":7}}},"instead":[{"effect":"move-zone","what":{"ref":"that","filter":{"cls":"card"}},"to":{"zone":"battlefield"}}],"targetPolicy":"retain-original"}]}]}|ref:evaluated"#,
    ] {
        let (s, exp) = row.split_once('|').unwrap();
        let r = s
            .replace("$D", disc)
            .replace("$E", &each)
            .replace("$G", gain)
            .replace("$T", dtm);
        err_ref(j(&r), false, exp);
    }
    let keep = run_refs(j(r#"{"kind":"triggered","trigger":{"trigger":"gains-life","who":{"player":"you"}},"effects":[{"steps":[{"effect":"put-counters","on":{"ref":"self"},"counter":{"type":"+1/+1"},"count":{"amount":"that-much"}}]},{"steps":[{"effect":"draw","who":{"player":"you"},"amount":{"amount":"that-much"}}]}]}"#), true).unwrap();
    for p in ["/effects/0/steps/0/count", "/effects/1/steps/0/amount"] {
        assert!(keep.contains(
            &json!({"path":p,"ref":{"ref":"step-result","step":"/trigger","role":"quantity"}})
        ));
    }
}

#[test]
fn spans_pronouns_modes_moved_objects_other_static_members_and_zone_owners() {
    assert!(run_refs(ab(ATT, 0), false).is_err());
    let att_t = ast::decode_ability_value(ab(ATT, 0)).unwrap();
    let cl_t = ast::decode_ability_value(ab(CLERIC, 0)).unwrap();
    let txt = |r| {
        j(r)["faces"][0]["result"]["lines"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(
        spans(
            &att_t,
            &SpanFields::new(&att_t),
            &format!("{} Draw a card.", txt(ATT))
        )
        .is_err()
    );
    assert!(
        spans(
            &cl_t,
            &SpanFields::new(&cl_t),
            txt(CLERIC).rsplit_once('\n').unwrap().0
        )
        .is_err()
    );

    let tap = j(
        r#"{"steps":[{"effect":"tap","what":{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1},"selectionId":"t"}}]}"#,
    );
    let pump = j(
        r#"{"effect":"pump","what":{"ref":"it"},"power":{"sign":1,"amount":{"amount":"fixed","value":1}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}}}"#,
    );
    assert!(
        run_refs(
            json!({"kind":"spell","effects":[tap, {"steps":[pump]}]}),
            false
        )
        .is_ok()
    );
    let sac_act = |s| json!({"kind":"activated","costs":[{"cost":"sacrifice","what":{"ref":"this","noun":"creature"}}],"effects":[{"steps":[s]}]});
    assert!(run_refs(sac_act(pump), true).is_err());
    assert!(run_refs(sac_act(j(r#"{"effect":"damage","source":{"ref":"it"},"amount":{"amount":"fixed","value":1},"to":{"to":"any-target","selectionId":"v"}}"#)), true).is_ok());

    let mut refl = ab(fx!("1817acd5-5ed0-47b8-8e56-4715a488867e"), 1);
    refl["effects"][1]["steps"][0]["effects"][0]["steps"][0]["source"] =
        json!({"ref":"this","noun":"creature"});
    let rs = run_refs(refl.clone(), true).unwrap();
    assert!(rs.iter().any(
        |e| e["path"] == "/effects/1/steps/0/effects/0/steps/0/source"
            && e["scope"] == "/effects/1/steps/0"
    ));
    refl["effects"] = json!([refl["effects"][1].clone()]);
    err_ref(refl, true, "scope:nested-ability");

    let gix = |dr| {
        j(&format!(
            r#"{{"kind":"triggered","trigger":{{"trigger":"deals-damage","what":{{"ref":"filter","filter":{{"types":["creature"]}},"count":{{"amount":"fixed","value":1}}}},"combat":true,"to":{{"player":"an-opponent"}}}},"effects":[{{"steps":[{{"effect":"pay-cost","who":{{"player":"controller","of":{{"ref":"it"}}}},"costs":[{{"cost":"pay-life","amount":{{"amount":"fixed","value":1}}}}],"optional":true,"decidedBy":{{"player":"controller","of":{{"ref":"it"}}}}}}]}},{{"steps":[{{"effect":"draw","who":{{"player":"{dr}"}},"amount":{{"amount":"fixed","value":1}}}}],"condition":{{"condition":"preceding-action","who":{{"player":"they"}},"outcome":"performed"}},"conditionKind":"if"}}]}}"#
        ))
    };
    has_ref(
        gix("you"),
        true,
        r#"{"path":"/effects/1/condition/who","derived":{"relation":"controller","of":{"ref":"event-object","role":"deals-damage"}}}"#,
    );
    err_ref(gix("they"), true, "ref:ambiguous");

    let ex = j(
        r#"{"steps":[{"effect":"exile","what":{"ref":"library-cards","position":"top","count":{"amount":"fixed","value":2},"of":{"zone":"library","owner":"your"}}}]}"#,
    );
    let pl = j(
        r#"{"steps":[{"effect":"grant-play-permission","permission":{"who":{"player":"you"},"action":"play","what":{"ref":"that","filter":{"cls":"card"},"plural":true}},"duration":{"duration":"end-of-your-next-turn"}}]}"#,
    );
    let pm = j(
        r#"{"steps":[{"effect":"pump","what":{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":2},"upTo":true,"selectionId":"line:2:4"},"power":{"sign":1,"amount":{"amount":"fixed","value":2}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}},"duration":{"duration":"end-of-turn"}}]}"#,
    );
    let modal = |n: u32, opts| json!({"kind":"spell","effects":[{"steps":[{"effect":"modal","count":{"exactly":n},"options":opts}]}]});
    has_ref(
        modal(1, json!([{"effects":[ex, pl]}, {"effects":[pm]}])),
        false,
        r#"{"path":"/effects/0/steps/0/options/0/effects/1/steps/0/permission/what","ref":{"ref":"step-result","step":"/effects/0/steps/0/options/0/effects/0/steps/0","role":"objects"}}"#,
    );
    err_ref(
        modal(
            2,
            json!([{"effects":[ex]}, {"effects":[pl]}, {"effects":[pm]}]),
        ),
        false,
        "ref:unbound",
    );

    let mut tj = ab(fx!("89c5dec1-cefe-4ce3-a9df-b5cb9fa73b35"), 0);
    assert!(run_refs(tj.clone(), false).is_ok());
    let that = tj["effects"][1]["steps"][0]["amount"]["of"].clone();
    tj["effects"][1]["steps"][0] = json!({"effect":"destroy","what":that});
    err_ref(tj, false, "ref:moved");
    let mut h = ab(fx!("1e080c7d-102c-4d28-bcb9-62b36d400d13"), 1);
    let what = h["effects"][0]["steps"][0]["what"].clone();
    h["effects"][0]["steps"][0] = json!({"effect":"move-zone","what":what,"to":{"zone":"library","owner":"its-owner","position":"bottom"}});
    err_ref(h, true, "ref:moved");

    let act = |effs| json!({"kind":"activated","costs":[],"effects":effs});
    let tap_all = j(r#"{"effect":"tap","what":{"ref":"all","filter":{"other":true}}}"#);
    let draw =
        j(r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#);
    let tgt = j(
        r#"{"ref":"target","filter":{"cls":"permanent","other":true},"count":{"amount":"fixed","value":1},"selectionId":"p"}"#,
    );
    let gain =
        j(r#"{"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}"#);
    let cnt = json!({"effect":"put-counters","on":tgt,"counter":{"type":"+1/+1"},"count":{"amount":"counter-count","counter":{"type":"+1/+1"},"on":{"ref":"filter","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}}});
    has_ref(
        act(json!([{"steps":[tap_all]}])),
        true,
        r#"{"path":"/effects/0/steps/0/what/filter/other","ref":{"ref":"source"}}"#,
    );
    has_ref(
        act(json!([{"steps":[gain]}, {"steps":[{"effect":"tap","what":tgt}]}])),
        true,
        r#"{"path":"/effects/1/steps/0/what/filter/other","ref":{"ref":"source"}}"#,
    );
    err_ref(
        act(json!([{"steps":[draw, tap_all]}])),
        true,
        "other:later-instruction",
    );
    err_ref(
        act(
            json!([{"steps":[{"effect":"tap","what":{"ref":"any-target","other":true,"selectionId":"v"}}]}]),
        ),
        true,
        "other:target",
    );
    err_ref(
        act(json!([{"steps":[gain]}, {"steps":[cnt]}])),
        true,
        "other:context",
    );

    let dur = |w| json!({"kind":"triggered","trigger":{"trigger":"enters","what":{"ref":"this","noun":"creature"}},"effects":[{"steps":[{"effect":"pump","what":{"ref":"each","filter":{"other":true,"types":["creature"],"control":"you"}},"power":{"sign":1,"amount":{"amount":"fixed","value":1}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}},"duration":{"duration":"as-long-as","condition":{"condition":"remains","what":j(w),"zone":{"zone":"battlefield"}}}}]}]});
    has_ref(
        dur(r#"{"ref":"this","noun":"creature"}"#),
        true,
        r#"{"path":"/effects/0/steps/0/what/filter/other","ref":{"ref":"source"}}"#,
    );
    err_ref(dur(r#"{"ref":"it"}"#), true, "other:context");

    let dec = |ty| {
        j(&format!(
            r#"{{"kind":"triggered","trigger":{{"trigger":"attacks","what":{{"ref":"filter","filter":{{"types":["creature"]}},"count":{{"amount":"fixed","value":1}}}},"whom":[{{"player":"you"}},{{"ref":"filter","filter":{{"types":["{ty}"],"control":"you"}},"count":{{"amount":"fixed","value":1}}}}]}},"effects":[{{"steps":[{{"effect":"lose-life","who":{{"player":"controller","of":{{"ref":"that","filter":{{"types":["creature"]}}}}}},"amount":{{"amount":"fixed","value":1}}}}]}}]}}"#
        ))
    };
    assert!(
        run_refs(dec("planeswalker"), true)
            .unwrap()
            .iter()
            .any(|e| e["path"] == "/effects/0/steps/0/who/of" && e["ref"]["ref"] == "event-object")
    );
    err_ref(dec("creature"), true, "ref:ambiguous");

    let opal = j(
        r#"{"kind":"static","effect":{"static":"modify","what":{"ref":"each","filter":{"other":true,"nonSubtypes":["Aura"],"types":["enchantment"]}},"modifiers":[{"modifier":"types","change":{"cardTypes":{"operation":"add","types":["creature"]}}},{"modifier":"base-pt","power":{"amount":"attribute","of":{"ref":"it"},"attribute":"mana-value"},"toughness":{"amount":"attribute","of":{"ref":"it"},"attribute":"mana-value"},"valueScope":"each-affected-object"}]}}"#,
    );
    let r = run_refs(opal.clone(), true).unwrap();
    assert!(r.contains(&j(
        r#"{"path":"/effect/modifiers/1/power/of","ref":{"ref":"bound-var","id":"/effect/what"}}"#
    )));
    let (mut cond, mut flt, mut gr) = (opal.clone(), opal.clone(), opal);
    cond["effect"]["condition"] =
        j(r#"{"condition":"is-filter","what":{"ref":"it"},"filter":{"subtypes":["Wall"]}}"#);
    flt["effect"]["what"]["filter"]["characteristicRelations"] = j(
        r#"[{"relation":"shared-value","characteristic":"color","with":{"operand":"object","what":{"ref":"it"}}}]"#,
    );
    gr["effect"]["modifiers"][1] = j(
        r#"{"modifier":"abilities","abilities":[{"gained":"quoted","ability":{"kind":"activated","costs":[{"cost":"mana","symbols":["7"]}],"effects":[{"steps":[{"effect":"sacrifice","who":{"player":"you"},"what":{"ref":"it"}}]}]}}]}"#,
    );
    err_ref(cond, true, "ref:evaluated");
    err_ref(flt, true, "ref:unbound");
    assert!(run_refs(gr, true).map_or(true, |rs| {
        !rs.iter().any(|x| x["ref"]["ref"] == "bound-var")
    }));

    let cmdr =
        j(r#"{"ref":"commander","owner":{"player":"you"},"count":{"amount":"fixed","value":1}}"#);
    let pm2 = |w| json!({"static":"modify","what":w,"modifiers":[{"modifier":"pt","power":{"sign":1,"amount":{"amount":"fixed","value":2}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":2}}}]});
    let oth = pm2(j(
        r#"{"ref":"each","filter":{"other":true,"types":["creature"],"control":"you"}}"#,
    ));
    let lt = |eff| json!({"kind":"static","effect":{"static":"conditional","condition":{"condition":"control","who":{"player":"you"},"what":cmdr},"effect":eff}});
    has_ref(
        lt(oth.clone()),
        true,
        r#"{"path":"/effect/effect/what/filter/other","ref":{"ref":"source"}}"#,
    );
    err_ref(
        lt(json!({"static":"group","effects":[pm2(cmdr.clone()), oth]})),
        true,
        "other:context",
    );

    let pact = ab(fx!("281ea9b6-055a-4274-90b3-c74311a6f863"), 0);
    let r = run_refs(pact.clone(), false).unwrap();
    for p in [
        "/effects/0/steps/0/who",
        "/effects/0/steps/1/who",
        "/effects/0/bindings/0/value/of/zone/owner",
    ] {
        assert!(r.contains(&json!({"path":p,"ref":{"ref":"target","slot":0}})));
    }
    let (mut diff, mut cntd) = (pact.clone(), pact);
    diff["effects"][0]["steps"][1]["who"]["selectionId"] = json!("other");
    cntd["effects"][0]["steps"][0]["who"]["count"] = json!({"amount":"fixed","value":2});
    err_ref(diff, false, "ref:ambiguous");
    err_ref(cntd, false, "ref:ambiguous");
}
