use super::*;
use serde_json::{Value, json};

fn j(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}
fn code(f: Failure) -> String {
    crate::coverage::reason_code(&f.path, &f.reason, None)
}
fn prog() -> SpellProgram {
    SpellProgram::instructions(SpellTiming::Instant)
}
fn site() -> StaticSite<'static> {
    StaticSite {
        quoted: &|_| unreachable!(),
        keyword: &|_, _| Ok(None),
        block: 0,
        cause: &|_| unreachable!(),
    }
}
fn sourced_static<R>(raw: &Value, read: impl FnOnce(&ast::StaticEffect) -> R) -> R {
    let (ab, refs) = crate::references::source_fragment(json!({"kind":"static","effect":raw}));
    let _src = crate::references::install(&ab, &refs);
    let ast::Ability::Static(st) = &ab else {
        unreachable!()
    };
    read(&st.effect)
}
fn ls(raw: &Value) -> Result<Vec<StaticAbility>, Failure> {
    ast::StaticEffect::deserialize(raw).map_err(|e| unsupported("static", e.to_string()))?;
    sourced_static(raw, |e| lower_static(e, &site()))
}
fn run_s(s: ast::Sentence, ctx: Context) -> Result<SpellProgram, Failure> {
    let mut p = prog();
    let v = crate::compose::vars::VarIds::default();
    append_spell_effects(
        &mut p,
        &[s],
        0,
        &mut BTreeMap::new(),
        Scope::default(),
        ctx,
        &v,
    )?;
    Ok(p)
}

#[test]
fn targets_amounts_players_destinations_groups_and_bound_x() {
    let tgt = |ex: &str| {
        let mut w = j(
            r#"{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1},"selectionId":"line:0:1"}"#,
        );
        w.as_object_mut()
            .unwrap()
            .extend(j(ex).as_object().unwrap().clone());
        object(&w).unwrap()
    };
    let bind = |p: &mut SpellProgram, ex| {
        bind_printed_target(
            p,
            &mut BTreeMap::new(),
            &tgt(ex),
            TargetRequirement::Creature,
            None,
        )
    };
    let (mut opt, mut ctrl, mut gnd) = (prog(), prog(), prog());
    assert!(bind(&mut prog(), "{}").unwrap() == 0);
    bind(&mut opt, r#"{"upTo":true}"#).unwrap();
    bind(
        &mut ctrl,
        r#"{"filter":{"types":["creature"],"control":"you"}}"#,
    )
    .unwrap();
    bind(
        &mut gnd,
        r#"{"filter":{"types":["creature"],"control":"you","withoutAbility":["flying"]}}"#,
    )
    .unwrap();
    assert!(opt.has_optional_targets());
    assert!(ctrl.targets[0].domain == TargetDomain::ControlledBattlefieldPermanent);
    assert!(ctrl.targets[0].filter.as_ref().unwrap().types == [CardKind::Creature]);
    assert!(format!("{:?}", gnd.targets[0].filter).contains("NotKeyword { keyword: Flying }"));

    for row in [
        r#"{"upTo":false}|operand:target:up_to"#,
        r#"{"upTo":true,"count":{"amount":"fixed","value":2}}|operand:target:up_to"#,
        r#"{"count":{"amount":"fixed","value":2}}|operand:target:count"#,
        r#"{"filter":{"types":["creature"],"control":"you","withoutAbility":["banding"]}}|operand:target_filter:without_ability:banding"#,
    ] {
        let (ex, exp) = row.split_once('|').unwrap();
        assert!(code(bind(&mut prog(), ex).unwrap_err()) == exp);
    }
    for fld in ["control", "other"] {
        let mut w = j(
            r#"{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1},"selectionId":"line:0:1"}"#,
        );
        w["filter"][fld] = Value::Null;
        assert!(code(object(&w).unwrap_err()) == format!("operand:object:null:{fld}"));
    }
    let all = object(&j(r#"{"ref":"all","filter":{"types":["creature"]}}"#)).unwrap();
    let e = bind_printed_target(
        &mut prog(),
        &mut BTreeMap::new(),
        &all,
        TargetRequirement::Permanent,
        None,
    );
    assert!(code(e.unwrap_err()) == "operand:target:ref_all");

    let amt = |s| fixed_positive_amount(&typed::<ast::Amount>(&j(s), "amount").unwrap());
    let ply = |s| {
        lower_player_ref(
            &mut prog(),
            &mut BTreeMap::new(),
            serde_json::from_str(s).unwrap(),
            Context::Activated,
        )
    };
    let dst = |s| lower_zone_destination(&typed(&j(s), "destination").unwrap());
    assert!(amt(r#"{"amount":"fixed","value":3}"#).unwrap() == Quantity::from(3));
    assert!(
        code(amt(r#"{"amount":"fixed","value":0}"#).unwrap_err()) == "operand:amount:fixed:range"
    );
    assert!(code(amt(r#"{"amount":"x"}"#).unwrap_err()) == "operand:amount:x");
    assert!(ply(r#"{"player":"you"}"#).unwrap() == PlayerExpr::you(Context::Activated));
    assert!(code(ply(r#"{"player":"that-player"}"#).unwrap_err()) == "operand:player:that_player");
    assert!(code(ply(r#"{"player":"each-player"}"#).unwrap_err()) == "operand:player:each_player");
    assert!(
        dst(r#"{"zone":"library","owner":"its-owner","position":"top"}"#).unwrap()
            == kir::Destination::OwnerLibraryTop
    );
    assert!(
        code(dst(r#"{"zone":"battlefield"}"#).unwrap_err()) == "operand:destination:battlefield"
    );

    let s = serde_json::from_str(r#"{"steps":[{"effect":"pump","what":{"ref":"target","filter":{"types":["creature"],"control":"you"},"count":{"amount":"fixed","value":2},"selectionId":"line:0:1"},"power":{"sign":1,"amount":{"amount":"fixed","value":2}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":2}},"duration":{"duration":"end-of-turn"}},{"effect":"gain-abilities","what":{"ref":"target","filter":{"types":["creature"],"control":"you"},"count":{"amount":"fixed","value":2},"selectionId":"line:0:1"},"abilities":[{"gained":"keyword","keyword":{"keyword":"flying"}}],"duration":{"duration":"end-of-turn"}}]}"#).unwrap();
    let p = run_s(s, Context::Spell).unwrap();
    // CR 608.2f, 613.7b: each change is one effect over both members.
    let whole: Vec<_> = p
        .instructions
        .iter()
        .map(|Instruction::Kernel { node, .. }| node.batches_targets(2))
        .collect();
    assert!(
        (p.target_group(), p.has_optional_targets()) == (Some(2), false) && whole == [true, true]
    );
    let dmg = serde_json::from_str(r#"{"steps":[{"effect":"damage","source":{"ref":"this","noun":"creature"},"amount":{"amount":"fixed","value":3},"to":{"to":"object","ref":{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":2},"selectionId":"line:0:8"}}}]}"#).unwrap();
    assert!(
        code(run_s(dmg, Context::Triggered).unwrap_err()) == "operand:target:count:damage_source"
    );

    let cr = r#"{"amount":"count","of":{"types":["creature"],"control":"you"}}"#;
    let draw = r#"{"effect":"draw","who":{"player":"you"},"amount":{"amount":"x"}}"#;
    let mill = r#"{"effect":"mill","who":{"player":"you"},"amount":{"amount":"x"}}"#;
    let pump = r#"{"effect":"pump","what":{"ref":"target","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1},"selectionId":"line:0:0"},"power":{"sign":1,"amount":{"amount":"x"}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":0}},"duration":{"duration":"end-of-turn"}}"#;
    let bx = |st: &str, val: &str| {
        let raw = format!(r#"{{"steps":[{st}],"bindings":[{{"variable":"x","value":{val}}}]}}"#);
        run_s(ast::Sentence::deserialize(j(&raw)).unwrap(), Context::Spell)
    };
    assert!(bx(draw, cr).is_ok() && bx(mill, cr).is_ok());
    assert!(
        bx(
            draw,
            r#"{"amount":"plus","a":{"amount":"fixed","value":1},"b":{"amount":"fixed","value":1}}"#
        )
        .is_ok()
    );
    for row in [
        "PD|CR|operand:bindings:reread_after_change",
        r#"MD|{"amount":"count","of":{"cls":"card","zone":{"zone":"graveyard","owner":"your"}}}|operand:bindings:reread_after_change"#,
        r#"D|{"amount":"plus","a":{"amount":"fixed","value":1},"b":{"amount":"x"}}|operand:bindings:plus"#,
        r#"D|{"amount":"attribute-extremum","extremum":"minimum","attribute":"power","among":{"types":["creature"],"control":"you"}}|operand:bindings:attribute_extremum:minimum"#,
    ] {
        let p: Vec<_> = row.split('|').collect();
        let st = match p[0] {
            "PD" => format!("{pump},{draw}"),
            "MD" => format!("{mill},{draw}"),
            _ => draw.into(),
        };
        assert!(code(bx(&st, if p[1] == "CR" { cr } else { p[1] }).unwrap_err()) == p[2]);
    }
}

#[test]
fn static_entry_choices_it_scope_reveal_and_cda_pt() {
    for row in [
        r#"{"effect":"choose-value","who":{"player":"you"},"category":"creature-type"}|CreatureType"#,
        r#"{"effect":"choose-value","who":{"player":"you"},"category":"color"}|excluding: []"#,
        r#"{"effect":"choose-value","who":{"player":"you"},"category":"color","excluding":["green"]}|excluding: [G]"#,
        r#"{"effect":"choose-object","who":{"player":"you"},"what":{"player":"a-player"}}|opponent: false"#,
        r#"{"effect":"choose-object","who":{"player":"you"},"what":{"player":"an-opponent"}}|opponent: true"#,
    ] {
        let (step, needle) = row.split_once('|').unwrap();
        let mut raw =
            json!({"static":"as-enters","what":{"ref":"self"},"effects":[{"steps":[j(step)]}]});
        assert!(format!("{:?}", ls(&raw).unwrap()).contains(needle));
        let mut b = raw.clone();
        b["effects"][0]["bindings"] = json!([]);
        raw["effects"][0]["steps"][0]["optional"] = json!(true);
        assert!(ls(&b).unwrap_err().reason == "static:entry-choice:as-enters");
        assert!(ls(&raw).unwrap_err().reason == "static:entry-choice:as-enters");
    }
    let cnt1 = j(
        r#"{"static":"as-enters","what":{"ref":"self"},"effects":[{"steps":[{"effect":"choose-value","who":{"player":"you"},"category":"color","count":1}]}]}"#,
    );
    assert!(ls(&cnt1).unwrap_err().reason == "static:entry-choice:as-enters");

    let ab = ast::Ability::deserialize(j(r#"{"kind":"static","effect":{"static":"modify","what":{"ref":"it"},"modifiers":[{"modifier":"pt","power":{"sign":1,"amount":{"amount":"fixed","value":1}},"toughness":{"sign":1,"amount":{"amount":"fixed","value":1}}}]}}"#)).unwrap();
    let mut path = String::new();
    ab.visit_operands(|at, n| {
        if matches!(n, ast::AbilityNode::Object(ast::ObjectRef::It(_))) {
            path = at.into();
        }
    });
    let low_it = |refs: Value| {
        let rs: Vec<crate::resolution::RefEntry> = serde_json::from_value(refs).unwrap();
        let _acc = crate::references::install(&ab, &rs);
        let ast::Ability::Static(st) = &ab else {
            unreachable!()
        };
        lower_static(&st.effect, &site())
    };
    assert!(low_it(json!([{"path":path,"ref":{"ref":"source"}}])).is_ok());
    for rs in [
        json!([]),
        json!([{"path":path,"scope":"grant","ref":{"ref":"source"}}]),
        json!([{"path":path,"ref":{"ref":"target","slot":0}}]),
        json!([{"path":path,"ref":{"ref":"attached-to"}}]),
    ] {
        assert!(low_it(rs).unwrap_err().reason == "static:scope:it");
    }

    let rev = |what: Value| json!({"static":"entry-choice","what":{"ref":"this","noun":"land"},"who":{"player":"you"},"costs":[{"cost":"reveal","what":what}],"declined":{"tapped":true}});
    let hand = |flt, n: i64| {
        let mut f = j(flt);
        (f["cls"], f["zone"]) = (json!("card"), json!({"zone":"hand","owner":"your"}));
        json!({"ref":"filter","filter":f,"count":{"amount":"fixed","value":n}})
    };
    let ok = format!(
        "{:?}",
        ls(&rev(hand(
            r#"{"allOf":[{"anyOf":[{"subtypes":["Plains"]},{"subtypes":["Island"]}]}]}"#,
            1
        )))
        .unwrap()
    );
    assert!(ok.contains("RevealOrEnterTapped") && ok.contains("Plains") && ok.contains("Island"));
    for row in [
        r#"2|{"subtypes":["Elf"]}|static:entry-choice:reveal:count"#,
        r#"1|{}|static:entry-choice:reveal:unfiltered"#,
        r#"1|{"subtypes":["Elf"],"control":"you"}|operand:filter:library_card:control"#,
    ] {
        let p: Vec<_> = row.split('|').collect();
        assert!(code(ls(&rev(hand(p[1], p[0].parse().unwrap()))).unwrap_err()) == p[2]);
    }
    let gy = j(
        r#"{"ref":"filter","filter":{"subtypes":["Elf"],"cls":"card","zone":{"zone":"graveyard","owner":"your"}},"count":{"amount":"fixed","value":1}}"#,
    );
    assert!(code(ls(&rev(gy)).unwrap_err()) == "static:entry-choice:reveal:zone");

    use crate::assemble::{printed_stat, stars_defined};
    let n = Quantity::from;
    for (s, exp) in [
        ("*", (n(0), Some(n(0)))),
        ("1+*", (n(1), Some(n(1)))),
        ("*+1", (n(1), Some(n(1)))),
        ("3", (n(3), None)),
    ] {
        assert!(printed_stat(s).unwrap() == exp);
    }
    assert!(
        ["7-*", "*\u{b2}", "+1", "+*"]
            .into_iter()
            .all(|b| printed_stat(b).is_err())
    );
    let cda = |v: Value| sourced_static(&v, characteristic_pt).unwrap();
    let cnt = j(
        r#"{"amount":"count","of":{"types":["creature"],"cls":"card","zone":{"zone":"graveyard","owner":"all-players"}}}"#,
    );
    let st = [cda(json!({"static":"group","effects":[{"static":"cda-pt","what":{"ref":"self"},"stat":"power","value":cnt},{"static":"cda-pt","what":{"ref":"self"},"stat":"toughness","value":{"amount":"plus","a":cnt,"b":{"amount":"fixed","value":1}}}]})).unwrap()];
    stars_defined(&st, &[Some(n(0)), Some(n(1))]).unwrap();
    assert!(
        stars_defined(&st, &[None, Some(n(1))]).unwrap_err().reason
            == "characteristic-defining ability for a printed number"
    );
    assert!(
        stars_defined(&st, &[Some(n(0)), Some(n(2))])
            .unwrap_err()
            .reason
            == "printed fixed term outside the characteristic-defining sum"
    );
    let miss = stars_defined(&[], &[Some(n(0)), None]).unwrap_err();
    assert!(
        (miss.path.as_str(), miss.reason.as_str())
            == (
                "source.power",
                "printed star without a characteristic-defining ability"
            )
    );
    let lt = j(
        r#"{"static":"cda-pt","what":{"ref":"self"},"stat":"both","value":{"amount":"life-total","of":{"player":"you"}}}"#,
    );
    assert!(code(cda(lt).unwrap_err()) == "static:cda-pt:amount:life_total");
    for row in [
        r#"{"control":"you","supertypes":["snow"]}|static:cda-pt:filter:supertypes:snow"#,
        r#"{"types":["creature"],"status":["face-down"]}|static:cda-pt:filter:status:face-down"#,
    ] {
        let (flt, exp) = row.split_once('|').unwrap();
        let v = json!({"static":"cda-pt","what":{"ref":"self"},"stat":"both","value":{"amount":"count","of":j(flt)}});
        assert!(code(cda(v).unwrap_err()) == exp);
    }
}
