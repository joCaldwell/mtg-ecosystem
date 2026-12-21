use super::*;
use crate::tests::CURRENT;
use serde_json::{Value, json};

macro_rules! card_fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}
pub(super) use card_fixture;
use card_fixture as fx;

const STRIP: &str = fx!("d21a89eb-7c5b-459a-acc7-12b20b13bf79");
const SEAL: &str = fx!("f14dbb39-c9f9-4f64-b22a-38dba28f5b1e");
const MARSH: &str = fx!("6bc8fd7e-7616-484a-ac23-04d37c93733b");
const PIE: &str = fx!("1b9ec782-0ba1-41f1-bc39-d3302494ecb3");
const HYMN: &str = fx!("992d9a72-d34d-47d7-96fb-37f0efb515ef");
const KESSIG: &str = fx!("c6911265-54ef-4c16-bcf2-1ffb24b7d426");
const SPARK: &str = fx!("1817acd5-5ed0-47b8-8e56-4715a488867e");
const ATT: &str = fx!("045a9d3d-c20d-427f-a77b-0bffc6f55526");
const TEMP: &str = fx!("f0adab66-c3fe-4989-b7c8-ab7bdc7f0fd1");
const JADE: &str = fx!("177248b7-f3fd-42f8-b325-2625a2bb28ff");
const THOR: &str = fx!("ec9b74d0-e4fe-4764-b628-992a62f2a1cf");
const REGENT: &str = fx!("bb1c6266-5e25-4a5b-b15a-faeda3ce04dc");
const KW_ERR: &str = "printed keyword line differs from its keywords";

pub(super) enum Fixture<'a> {
    Exact(&'a str),
    Edited(&'a EditedSource),
}
pub(super) struct EditedSource {
    original: String,
    row: Value,
}
impl<'a> From<&'a str> for Fixture<'a> {
    fn from(r: &'a str) -> Self {
        Self::Exact(r)
    }
}
impl<'a> From<&'a EditedSource> for Fixture<'a> {
    fn from(e: &'a EditedSource) -> Self {
        Self::Edited(e)
    }
}

pub(super) fn edit_source<'a>(
    f: impl Into<Fixture<'a>>,
    edit: impl FnOnce(&mut Value),
) -> EditedSource {
    let (original, mut row) = match f.into() {
        Fixture::Exact(raw) => (raw.to_owned(), j(raw)),
        Fixture::Edited(e) => (e.original.clone(), e.row.clone()),
    };
    edit(&mut row);
    EditedSource { original, row }
}

fn sync(row: &mut Value) {
    let res = &mut row["faces"][0]["result"];
    let abs = res["abilities"].as_array().unwrap().clone();
    for (i, ab) in abs.into_iter().enumerate() {
        res["lines"][i]["ability"] = ab;
    }
}

pub(super) fn edited_card(arc: &AcceptedArchive, ed: &EditedSource) -> Result<CardSource, Failure> {
    let mut card = ingest::read_card(&ingest::verify_current_fixture(arc, &ed.original)?)?;
    let shape = &ed.row["source"];
    card.source = decode(&shape.to_string(), "source")?;
    card.record.source = serde_json::value::to_raw_value(shape).unwrap();
    card.record.source_sha256 = sha256(card.record.source.get().as_bytes());
    let mut abs = Vec::new();
    for (i, (src, res)) in card.faces.iter_mut().enumerate() {
        let f = shape.get("card_faces").map_or(shape, |fs| &fs[i]);
        *src = decode(&f.to_string(), "source.face")?;
        let prev = std::mem::take(&mut res.lines);
        *res = decode(&ed.row["faces"][i]["result"].to_string(), "faces.result")?;
        for (l, v) in res.lines.iter_mut().zip(prev) {
            if l.text == v.text {
                l.node_starts = v.node_starts;
            }
        }
        abs.push(res.abilities.get());
    }
    card.ast_sha256 = sha256(format!("[{}]", abs.join(",")).as_bytes());
    card.verified_faces = false;
    Ok(card)
}

pub(super) fn accounted(
    raw: &str,
    idx: usize,
    eff: Option<Vec<Value>>,
) -> Result<(resolution::Resolution, ast::Ability), Failure> {
    let ed = edit_source(raw, |row| {
        if let Some(eff) = eff {
            row["faces"][0]["result"]["abilities"][idx]["effects"] = eff.into();
            sync(row);
        }
    });
    let arc = accepted_manifest(CURRENT).unwrap();
    let (res, mut typed) = block_account::account(&mut edited_card(arc, &ed)?)?;
    Ok((res, typed.swap_remove(0).0.swap_remove(idx)))
}

fn lower<'a>(a: &AcceptedArchive, f: impl Into<Fixture<'a>>) -> Result<Definition, Failure> {
    match f.into() {
        Fixture::Exact(raw) => crate::catalog::lower_archive_fixture(a, raw),
        Fixture::Edited(ed) => compose_card(a, edited_card(a, ed)?, None),
    }
}
pub(super) fn compile<'a>(h: &str, f: impl Into<Fixture<'a>>) -> CompileResult {
    let a = accepted_manifest(h).map_err(|e| invalid("manifest", e));
    compile_result(a.and_then(|a| lower(a, f)))
}
pub(super) fn lowered_fixture<'a>(raw: impl Into<Fixture<'a>>) -> Definition {
    let CompileResult::Lowered { definition } = compile(CURRENT, raw) else {
        panic!("expected lowering")
    };
    *definition
}
pub(super) fn reject_reason<'a>(raw: impl Into<Fixture<'a>>) -> String {
    match compile(CURRENT, raw) {
        CompileResult::Unsupported { reason, .. } | CompileResult::Invalid { reason, .. } => reason,
        CompileResult::Lowered { .. } => panic!("lowered unexpectedly"),
    }
}
pub(super) fn composed<'a>(raw: impl Into<Fixture<'a>>) -> Definition {
    let d = lowered_fixture(raw);
    assert!(d.capabilities.contains(&Capability::ComposedAbilityV1));
    d
}
pub(super) fn changed<'a>(raw: impl Into<Fixture<'a>>, f: impl FnOnce(&mut Value)) -> EditedSource {
    edit_source(raw, |row| {
        f(row);
        sync(row);
    })
}
pub(super) fn blockers<'a>(a: &AcceptedArchive, f: impl Into<Fixture<'a>>) -> Blockers {
    match f.into() {
        Fixture::Exact(raw) => {
            match ingest::read_card(&ingest::verify_current_fixture(a, raw).unwrap()) {
                Ok(card) => probe_blockers(a, card),
                Err(failure) => Blockers {
                    card: Some(failure),
                    ..Blockers::default()
                },
            }
        }
        Fixture::Edited(ed) => probe_blockers(a, edited_card(a, ed).unwrap()),
    }
}

fn j(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}
fn set_ptr(root: &mut Value, ptr: &str, val: Option<Value>) {
    let (p, k) = ptr.rsplit_once('/').unwrap();
    match (root.pointer_mut(p).unwrap(), val) {
        (Value::Object(m), Some(v)) => _ = m.insert(k.into(), v),
        (Value::Object(m), None) => _ = m.remove(k),
        (Value::Array(a), Some(v)) => a[k.parse::<usize>().unwrap()] = v,
        (Value::Array(a), None) => _ = a.remove(k.parse::<usize>().unwrap()),
        _ => panic!("bad ptr {ptr}"),
    }
}
fn patch(raw: &str, spec: &str) -> EditedSource {
    let p: Vec<_> = spec.splitn(3, '|').collect();
    let blk: usize = p[0].parse().unwrap();
    let val = (!p[2].is_empty()).then(|| j(p[2]));
    changed(raw, |r| {
        set_ptr(&mut r["faces"][0]["result"]["abilities"][blk], p[1], val)
    })
}
fn retext(raw: &str, from: &str, to: &str) -> EditedSource {
    changed(raw, |r| {
        let rep = |v: &mut Value| *v = json!(v.as_str().unwrap().replace(from, to));
        rep(&mut r["source"]["oracle_text"]);
        rep(&mut r["faces"][0]["result"]["lines"][0]["text"]);
    })
}
fn lc<'a>(f: impl Into<Fixture<'a>>) -> Result<Definition, Failure> {
    lower(accepted_manifest(CURRENT).unwrap(), f)
}
fn err_r<'a>(f: impl Into<Fixture<'a>>) -> String {
    lc(f).unwrap_err().reason
}
fn code<'a>(raw: impl Into<Fixture<'a>>) -> String {
    let f = lc(raw).unwrap_err();
    crate::coverage::reason_code(&f.path, &f.reason, None)
}
fn node0(p: &SpellProgram) -> &kir::Node {
    let [Instruction::Kernel { node, .. }] = p.instructions.as_slice() else {
        panic!()
    };
    node
}
fn dbg(v: impl std::fmt::Debug) -> String {
    format!("{v:?}")
}
fn has(s: &str, ns: &str) {
    for n in ns.split('|') {
        assert!(s.contains(n), "missing `{n}` in {s}");
    }
}
fn read_rest(
    raw: Option<Value>,
    you: bool,
) -> Result<(SpellTiming, Option<ActivationRestriction>), Failure> {
    let r = raw
        .map(ast::decode_activation_restriction_value)
        .transpose()
        .map_err(|e| unsupported("r", e.to_string()))?;
    let p = if you {
        PlayerExpr::you(Context::Activated)
    } else {
        PlayerExpr::opponents(Context::Activated)
    };
    activation_restrictions::lower(r.as_ref(), &|_| Ok(Some(p.clone())))
}
fn sourced_costs(raw: &str) -> Result<ActivationCost<kir::Amount>, Failure> {
    let (ab, refs) =
        crate::references::source_fragment(json!({"kind":"activated","costs":j(raw),"effects":[]}));
    let _src = crate::references::install(&ab, &refs);
    let ast::Ability::Activated(act) = &ab else {
        unreachable!()
    };
    costs::lower(&act.costs)
}

#[test]
fn turn_facts_history_and_event_gates() {
    use kir::HistoryWindow as W;
    let arc = accepted_manifest(CURRENT).unwrap();
    let cond_at = |raw, ptr| {
        ingest::verify_current_fixture(arc, raw).unwrap();
        ast::decode_condition_value(j(raw).pointer(ptr).unwrap().clone()).unwrap()
    };
    let fact = |v: Value| {
        turn_facts::lower(&ast::decode_condition_value(v).unwrap(), &|w| {
            unsupported("c", w)
        })
    };

    let (res, drag) = accounted(fx!("6aa96a6e-9a88-4662-aa26-b4c16c0ef650"), 0, None).unwrap();
    let _refs = crate::references::install(&drag, res.block_refs(0).unwrap());
    let ast::Ability::Triggered(d) = &drag else {
        panic!()
    };
    let q = turn_facts::lower(d.condition.as_deref().unwrap(), &|w| unsupported("c", w))
        .unwrap()
        .unwrap()
        .query;
    assert!(q.window == W::Combat && dbg(&q.event).contains("CombatDeclaration"));

    let ph = cond_at(
        fx!("3029df1d-d02a-4fed-8ab4-000a2096f823"),
        "/faces/0/result/abilities/0/effects/1/condition",
    );
    for w in [W::CastInProgress, W::CommittedCast] {
        let q = turn_facts::spell_cast(&ph, w).unwrap().query;
        assert!(q.window == w && dbg(&q.event).contains("Main") && q.check().is_ok());
    }
    let paid = cond_at(
        fx!("c9cd57f6-1f69-4ea1-9672-ca944759c7e8"),
        "/faces/0/result/abilities/1/effects/0/condition",
    );
    let c = turn_facts::spell_cast(&paid, W::CommittedCast).unwrap();
    assert!(c.query.check().is_ok() && c.cmp == kir::Cmp::AtLeast && c.value == 3.into());
    assert!(dbg(&c.query.aggregate).contains("ManaSpent { color: Some(C) }"));
    assert!(turn_facts::spell_cast(&paid, W::CastInProgress).is_none());

    let mut mv = j(
        r#"{"condition":"zone-change-history","event":"put-into-zone","subject":{"match":"filter","filter":{"allOf":[{"anyOf":[{"types":["artifact"]},{"types":["creature"]}]}]},"comparison":{"op":"ge","value":{"amount":"fixed","value":2}}},"from":{"zone":"battlefield"},"to":{"zone":"graveyard","owner":"any"},"during":"last-turn"}"#,
    );
    has(
        &dbg(&fact(mv.clone()).unwrap().unwrap().query),
        "PreviousTurn|Count|AnyOf",
    );
    set_ptr(
        &mut mv,
        "/subject/filter/allOf/0/anyOf/1/status",
        Some(json!(["tapped"])),
    );
    assert!(
        fact(mv.clone())
            .err()
            .unwrap()
            .reason
            .ends_with("retained appearance: Tapped")
    );
    set_ptr(&mut mv, "/to/owner", Some(json!("your")));
    assert!(fact(mv).err().unwrap().reason == "zone_change_history:route");

    let placed = j(
        r#"{"condition":"player-action-history","who":{"player":"you"},"action":{"action":"put-counters","counter":"any","on":{"match":"filter","filter":{"types":["creature"]}}},"comparison":{"op":"ge","value":{"amount":"fixed","value":1}},"during":"this-turn"}"#,
    );
    has(
        &dbg(&fact(placed.clone()).unwrap().unwrap().query),
        "Turn|Exists|CountersPlaced",
    );
    for row in [
        r#"/who/player|"an-opponent"|counter_placer"#,
        r#"/action/counter|{"type":"+1/+1"}|counter_kind"#,
        r#"/action/on|{"match":"object","what":{"ref":"this","noun":"creature"}}|counter_holder"#,
        r#"/during|"last-turn"|counters_window"#,
        r#"/comparison/value/value|2|counter_count"#,
    ] {
        let p: Vec<_> = row.split('|').collect();
        let mut bad = placed.clone();
        set_ptr(&mut bad, p[0], Some(j(p[1])));
        assert!(fact(bad).err().unwrap().reason == format!("player_action_history:{}", p[2]));
    }

    let cr = Card {
        kind: CardKind::Creature,
        additional_types: &[],
        subtypes: &[],
        door: None,
    };
    let gate = |ev, c| {
        let raw = json!({"kind":"triggered","trigger":{"trigger":"event-gated","event":j(ev),"gate":{"gate":"condition","condition":j(c)}},"effects":[]});
        let (ab, refs) = crate::references::source_fragment(raw);
        let _src = crate::references::install(&ab, &refs);
        let ast::Ability::Triggered(t) = &ab else {
            unreachable!()
        };
        events::pattern(&cr, &t.trigger)
    };
    let atk = r#"{"trigger":"attacks","what":{"ref":"this","noun":"creature"}}"#;
    let mon = r#"{"condition":"designation","who":{"player":"you"},"designation":"monarch"}"#;
    let dino = r#"{"condition":"control","who":{"player":"you"},"what":{"ref":"filter","filter":{"subtypes":["Dinosaur"]},"count":{"amount":"fixed","value":1}}}"#;
    assert!(dbg(gate(atk, mon).unwrap()).contains("Monarch"));
    assert!(gate(atk, dino).unwrap().1.is_some());
    let cast = r#"{"trigger":"cast","who":{"player":"an-opponent"},"what":{"cls":"spell"}}"#;
    assert!(gate(cast, dino).unwrap_err().reason == "trigger:event_gated:cast");
}

#[test]
fn cost_terms_and_timing_restrictions() {
    let an = r#"{"cost":"sacrifice","what":{"ref":"filter","filter":{"types":["creature"]},"count":{"amount":"fixed","value":1}}}"#;
    for row in [
        r#"[{"cost":"mana","symbols":["2"]},{"cost":"tap-self"},{"cost":"sacrifice","what":{"ref":"this","noun":"artifact"}}];Mana|TapSource|Source { action: Sacrifice }"#,
        r#"[{"cost":"tap-self"},{"cost":"sacrifice","what":{"ref":"filter","filter":{"types":["artifact"],"other":true},"count":{"amount":"fixed","value":2}}}];count: Fixed(Quantity(2))|another: true"#,
        r#"[{"cost":"mana","symbols":["B"]},{"cost":"pay-life","amount":{"amount":"fixed","value":1}},{"cost":"remove-counters","counter":{"type":"+1/+1"},"count":{"amount":"fixed","value":1},"from":{"ref":"this","noun":"creature"}}];PayLife|RemoveSourceCounters"#,
        r#"[{"cost":"sacrifice","what":{"ref":"this","noun":"artifact"}},$A];Source|Chosen"#,
    ] {
        let (c, ns) = row.split_once(';').unwrap();
        has(&dbg(sourced_costs(&c.replace("$A", an)).unwrap().0), ns);
    }
    for bad in [
        "[]",
        r#"[{"cost":"tap-self"},{"cost":"tap-self"}]"#,
        r#"[{"cost":"mana","symbols":["1"]},{"cost":"mana","symbols":["1"]}]"#,
        &format!("[{an},{an}]"),
    ] {
        assert!(sourced_costs(bad).is_err());
    }

    assert!(lc(&patch(SEAL, r#"0|/restriction|{"restriction":"sorcery"}"#)).is_err());
    let s0 = retext(
        SEAL,
        "enchantment.",
        "enchantment. Activate only as a sorcery.",
    );
    let sorc = changed(&s0, |r| {
        r["faces"][0]["result"]["abilities"][0]["restriction"] = j(r#"{"restriction":"sorcery"}"#);
    });
    assert!(lowered_fixture(&sorc).activated[0].program.timing == SpellTiming::MainPhase);
    assert!(composed(SEAL).activated[0].program.timing == SpellTiming::Instant);

    let tim = |s: Option<&str>| read_rest(s.map(j), true);
    assert!(tim(None).unwrap() == (SpellTiming::Instant, None));
    assert!(tim(Some(r#"{"restriction":"sorcery","turn":"your"}"#)).is_err());
    let lands = r#"{"restriction":"condition","condition":{"condition":"control-count","who":{"player":"you"},"of":{"types":["land"]},"comparison":{"op":"ge","value":{"amount":"fixed","value":5}}}}"#;
    for row in [
        r#"{"restriction":"all-of","restrictions":[{"restriction":"sorcery"},{"restriction":"once-each-turn"}]}|MainPhase|once_each_turn: true"#,
        r#"{"restriction":"timing","turn":"your","phase":"upkeep"}|Instant|YourUpkeep"#,
        r#"{"restriction":"all-of","restrictions":[{"restriction":"sorcery"},{"restriction":"condition","condition":{"condition":"count","of":{"cls":"card","zone":{"zone":"graveyard","owner":"your"}},"comparison":{"op":"ge","value":{"amount":"fixed","value":7}}}}]}|MainPhase|Graveyard"#,
    ] {
        let (raw, ns) = row.split_once('|').unwrap();
        has(&dbg(tim(Some(raw)).unwrap()), ns);
    }
    assert!(dbg(tim(Some(lands)).unwrap().1).contains("AtLeast"));
    assert!(read_rest(Some(j(lands)), false).is_err());
    for row in [
        r#"/condition/comparison|{"op":"ge","value":{"amount":"x"}}"#,
        r#"/condition/of|{"types":["land"],"zone":{"zone":"graveyard"}}"#,
        r#"/condition/of|{"types":["land"],"control":"you"}"#,
    ] {
        let (ptr, val) = row.split_once('|').unwrap();
        let mut w = j(lands);
        set_ptr(&mut w, ptr, Some(j(val)));
        assert!(read_rest(Some(w), true).is_err());
    }
    let ctrl = |f| {
        let s = format!(
            r#"{{"restriction":"condition","condition":{{"condition":"control","who":{{"player":"you"}},"what":{{"ref":"filter","filter":{f},"count":{{"amount":"fixed","value":1}}}}}}}}"#
        );
        tim(Some(&s)).is_ok()
    };
    assert!(ctrl(
        r#"{"types":["land"],"anyOf":[{"subtypes":["Island"]},{"subtypes":["Mountain"]}]}"#
    ));
    assert!(
        !ctrl(r#"{"supertypes":["snow"],"types":["land"]}"#)
            && !ctrl(r#"{"anyOf":[{"subtypes":["Island"]}]}"#)
    );
}

#[test]
fn printed_actions_operands_and_symbols() {
    let cards = [
        fx!("c6207f6a-a624-4754-88f5-dbe700c841ff"),
        HYMN,
        fx!("42bf259d-4bb9-49c3-b4ec-223dca62f4d6"),
        KESSIG,
        fx!("4262a726-d1da-4bdc-ab14-73212aa83f9c"),
        fx!("55eb9310-f24b-410b-850b-a7d0d5117946"),
        fx!("539f5396-d99a-417d-a84c-dff7930b5900"),
        fx!("b0b6be0c-41cf-4757-9f0e-87227b6ba6b3"),
        fx!("a8abd966-de7b-46a3-8ac7-8747ab35653a"), // Wheel of Fortune
        fx!("abc37d6c-6300-47b5-a679-9db5b83eb54f"), // Syphon Mind
        fx!("c724dd2e-c62d-4a20-a1b9-54264d0b811a"), // Indignation
        fx!("c6f76fa7-095e-4bfe-a38c-5c4531880880"),
    ];
    for c in cards {
        lc(c).unwrap();
    }
    let mut aura = lc(cards[11]).unwrap();
    let pacifism = lc(fx!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330")).unwrap();
    aura.spell.as_mut().unwrap().targets = pacifism.spell.unwrap().targets;
    assert!(kir::definition_tiers(&aura).is_err());
    let hv = lc(HYMN).unwrap().spell.unwrap();
    assert!(dbg(hv.instructions[0].verb().unwrap()).contains("random: true"));
    for row in [
        "11|1|/effects/1/steps/0/amount/value|2|printed:action:/effects/1/steps/0",
        r#"11|1|/effects/1/steps/0/amount|{"amount":"attribute-extremum","extremum":"maximum","attribute":"power","among":{"types":["creature"],"control":"you"}}|printed:action:/effects/1/steps/0"#,
        "0|0|/effects/0/steps/1/amount/value|3|printed:count:/effects/0/steps/1",
        r#"0|0|/effects/0/steps/1/who|{"player":"you"}|printed:recipient:/effects/0/steps/1"#,
        r#"0|0|/effects/0/steps/0/forEach|{"types":["creature"],"control":"you"}|printed:count:/effects/0/steps/0"#,
        "1|0|/effects/0/steps/0/random||printed:count:/effects/0/steps/0",
        r#"1|0|/effects/0/steps/0/what|"hand"|printed:count:/effects/0/steps/0"#,
        r#"8|0|/effects/0/steps/0/what|{"ref":"filter","filter":{"cls":"card"},"count":{"amount":"fixed","value":1}}|printed:count:/effects/0/steps/0"#,
        "9|0|/effects/0/steps/0/random|true|printed:count:/effects/0/steps/0",
        r#"10|0|/effects/0/steps/0/amount|{"amount":"fixed","value":2}|printed:count:/effects/0/steps/0"#,
        r#"2|1|/costs/0/symbols|["W/U"]|symbols:unread"#,
        r#"3|1|/costs/0/symbols|["X","R","R"]|symbols:unread"#,
        "3|1|/costs/1||symbols:unread",
        r#"3|1|/costs/0/symbols|["X","X","R","G"]|symbols:unprinted"#,
        "4|0|/effects/1/steps/0/count/value|3|symbols:unprinted",
        // Tune the Narrative prints {E}{E}. A computed award accounts for
        // one unit symbol, leaving the second unread (CR 107.14).
        r#"4|0|/effects/1/steps/0/count|{"amount":"attribute-extremum","extremum":"maximum","attribute":"power","among":{"types":["creature"],"control":"you"}}|symbols:unread"#,
        r#"5|0|/effects/0/steps/0/instead/0/mana/symbols|["G"]|symbols:unread"#,
        "6|0|/effect/modifiers/0/abilities/0/ability/costs|[]|symbols:unread",
    ] {
        let (ci, rest) = row.split_once('|').unwrap();
        let (spec, suf) = rest.rsplit_once('|').unwrap();
        let f = lc(&patch(cards[ci.parse::<usize>().unwrap()], spec)).unwrap_err();
        assert!(f.path == "account" && f.reason == format!("account:{suf}"));
    }
    let ed = changed(cards[5], |r| {
        let ab = &mut r["faces"][0]["result"]["abilities"][0];
        set_ptr(
            ab,
            "/effects/0/steps/0/original/mana/symbols",
            Some(j(r#"["G","G"]"#)),
        );
        set_ptr(
            ab,
            "/effects/0/steps/0/instead/0/mana/symbols",
            Some(j(r#"["G"]"#)),
        );
    });
    assert!(err_r(&ed) == "account:symbols:unprinted");
}

#[test]
fn composed_blocks_integrity_and_null_rejections() {
    let strip = composed(STRIP);
    strip.validate().unwrap();
    let marsh = composed(MARSH);
    marsh.validate().unwrap();
    let l = marsh.source_labels.as_ref().unwrap();
    assert!(marsh.triggered[0].program.targets[0].domain == TargetDomain::AnyPlayer);
    assert!((&l.statics[..], &l.triggered[..], &l.mana[..]) == (&[0], &[1], &[2]));
    let pie = composed(PIE);
    pie.validate().unwrap();
    assert!(pie.spell.unwrap().instructions.len() == 2);
    for k in ["binding", "bindingSha256", "resolution", "resolutionSha256"] {
        assert!(j(KESSIG).get(k).is_none());
    }

    for row in [
        "0|Create a Food token.|You may create a Food token.",
        "0|Create a Food token.|Create 4 Food tokens.",
        "1|you may pay {2}{R}.|you may pay {3}{R}.",
        "2|enchantment.|enchantment. Draw a card.",
    ] {
        let p: Vec<_> = row.split('|').collect();
        let c = [PIE, SPARK, SEAL][p[0].parse::<usize>().unwrap()];
        assert!(lc(&retext(c, p[1], p[2])).is_err());
    }
    let cs = [
        PIE,
        STRIP,
        SEAL,
        MARSH,
        fx!("d9722ec3-aa5e-4c69-8ff0-cef1b1839fa4"),
        fx!("492e0e6c-8c27-4376-938b-f8a8b6205810"),
    ];
    for row in [
        "4|0|/effects/1/steps/0/duration|",
        r#"5|1|/effect/abilities/0/keyword|{"keyword":"protection","from":[{"scope":"everything"}]}"#,
        "0|0|/effects/1/steps/0/optional|true",
        r#"0|0|/abilityWord|"Delirium""#,
        "1|1|/effects/0/steps/0/unless|true",
        r#"2|0|/costs/0/what/noun|"creature""#,
        r#"3|1|/condition|{"condition":"cards-in-hand","who":{"player":"you"},"comparison":{"op":"eq","value":{"amount":"fixed","value":0}}}"#,
    ] {
        let (ci, spec) = row.split_once('|').unwrap();
        assert!(lc(&patch(cs[ci.parse::<usize>().unwrap()], spec)).is_err());
    }
    assert!(lc(&changed(PIE, |r| r["source"]["keywords"] = json!(["Flash"]))).is_err());
    let mc = |c| lc(&changed(PIE, |r| r["source"]["mana_cost"] = json!(c)));
    let d1 = mc("{X}{X}{B/G}{B/P}").unwrap();
    assert!(
        (
            d1.characteristics.mana_cost_x,
            d1.characteristics.hybrid_mana.len()
        ) == (2, 2)
    );
    assert!(dbg(&d1.characteristics.hybrid_mana).contains("PayTwoLife"));
    let d2 = mc("{2/B}").unwrap();
    assert!(d2.characteristics.printed_mana_value() == 2.into());
    assert!(dbg(&d2.characteristics.hybrid_mana).contains("PayTwoGeneric"));
    for bad in ["{X}{B}{X}", "{2/C}", "{B/G/P}"] {
        assert!(mc(bad).is_err());
    }

    let uns = fx!("837182db-1bf3-4a2c-bd01-1af9d9873561");
    lc(uns).unwrap();
    for row in [
        "0|1|/effects/0/steps/0/who/selectionId|null|selectionId",
        r#"1|0|/effects/0/steps/0/what/filter/types|["creature",null]|types"#,
        "1|0|/effects/0/steps/0/what/filter/control|null|control",
    ] {
        let (ci, rest) = row.split_once('|').unwrap();
        let (spec, suf) = rest.rsplit_once('|').unwrap();
        let c = if ci == "0" { MARSH } else { uns };
        assert!(code(&patch(c, spec)) == format!("operand:ast:null:{suf}"));
    }
    let nul = edit_source(uns, |r| r["faces"][0]["result"]["abilities"] = Value::Null);
    assert!(code(&nul) == "operand:ast:null:abilities");
}

#[test]
fn kernel_control_choices_conditions_and_designations() {
    let study = composed(fx!("53236dd7-845a-444c-96d5-f41ed7325d8f"));
    let sphere = composed(fx!("0bd8917c-bec4-4603-bc3f-8e0c2afae56a"));
    let att = composed(ATT);
    let mach = composed(TEMP);
    let quel = composed(fx!("2ac27b74-aa44-412d-8099-ace5009628f0"));
    let t = kir::definition_tiers(&study).unwrap();
    assert!(
        t.admits(kir::ExecutionTier::Executes) && !t.admits(kir::ExecutionTier::HeadlessQualified)
    );
    assert!(study.requirements().contains(&Capability::KernelControlV1));
    has(
        &dbg(node0(&study.triggered[0].program)),
        "UnlessPays|Caster|Optional|Draw",
    );
    has(&dbg(node0(&sphere.triggered[0].program)), "IfPays|GainLife");
    has(&dbg(node0(&att.triggered[0].program)), "Optional|GainLife");
    let qs = serde_json::to_string(node0(&quel.triggered[0].program)).unwrap();
    has(&qs, r#""optional"|"card_type"|"instant"|"chosen_value""#);

    let insts = &mach.spell.as_ref().unwrap().instructions;
    has(&dbg(&insts[0]), "Move");
    let ex = dbg(&insts[1]);
    has(&ex, "If|Artifact|Draw");
    let ec = |cond: &str| {
        let d = composed(&patch(TEMP, &format!("0|/effects/1/condition|{cond}")));
        dbg(&d.spell.unwrap().instructions[1])
    };
    let orig = j(TEMP)["faces"][0]["result"]["abilities"][0]["effects"][1]["condition"].to_string();
    has(
        &ec(&format!(
            r#"{{"condition":"all-of","conditions":[{orig}]}}"#
        )),
        "All|Exists|Artifact",
    );
    let cc = |op, v| {
        ec(&format!(
            r#"{{"condition":"control-count","who":{{"player":"you"}},"of":{{"types":["artifact"]}},"comparison":{{"op":"{op}","value":{{"amount":"fixed","value":{v}}}}}}}"#
        ))
    };
    assert!(cc("ge", 1) == ex && cc("eq", 0).contains("Not { condition: Exists"));

    let warden = fx!("b50c1dd3-0495-427f-b5a9-9ac44a4554d1");
    let emb = fx!("87a82441-9dfb-49bd-8b9e-eaab2c552843");
    for row in [
        "you|Controller",
        "an-opponent|Opponents",
        "a-player|EachPlayer",
    ] {
        let (who, want) = row.split_once('|').unwrap();
        let d = lc(&patch(
            warden,
            &format!(r#"0|/condition/who|{{"player":"{who}"}}"#),
        ))
        .unwrap();
        has(
            &dbg(d.triggered[0].condition.intervening_if()),
            &format!("Monarch|{want}"),
        );
    }
    let ds = [warden, REGENT, emb];
    for row in [
        "0|0|/condition|abilities.condition:intervening_if_designation|_",
        "1|1|/effect/condition|static:conditional:designation|:",
        "2|1|/effects/1/condition|compose.control:condition_designation|_",
    ] {
        let p: Vec<_> = row.split('|').collect();
        let raw = ds[p[0].parse::<usize>().unwrap()];
        let sp1 = format!(r#"{}|{}/who|{{"player":"each-opponent"}}"#, p[1], p[2]);
        let sp2 = format!(r#"{}|{}/designation|"initiative""#, p[1], p[2]);
        assert!(code(&patch(raw, &sp1)) == format!("{}{}each", p[3], p[4]));
        assert!(code(&patch(raw, &sp2)) == format!("{}{}initiative", p[3], p[4]));
    }
}

#[test]
fn triggered_combat_and_printed_keywords() {
    let thor = lc(THOR).unwrap();
    assert!(thor.keywords == [KeywordAbility::Flying, KeywordAbility::Vigilance]);
    assert!(thor.triggered.len() == 2 && dbg(&thor.triggered).contains("NotType"));
    for (raw, want) in [
        (JADE, "Blocks|BecomesBlocked|PowerToughness"),
        (
            fx!("100b4440-c588-423e-93d2-23c9b595614d"),
            "Dies|Source|OwnGraveyardCard|Spirit|Optional",
        ),
        (
            fx!("088c9fa7-65ec-48c6-90cc-9087bc9df43e"),
            "Attacks|defender: None|PlusOnePlusOne",
        ),
        (
            fx!("c8de43a3-ebd3-4000-b343-a6ffed11d34d"),
            "AttacksAlone|Attacked",
        ),
    ] {
        has(&dbg(&lc(raw).unwrap().triggered[0]), want);
    }

    for bad in [
        patch(JADE, r#"0|/keywords/0/amount|"x""#),
        patch(JADE, "0|/keywords/0/amount|3"),
        changed(JADE, |r| r["source"]["keywords"] = json!([])),
        patch(THOR, r#"0|/keywords/3|{"keyword":"prowess","amount":1}"#),
    ] {
        assert!(lc(&bad).is_err());
    }
    let reword = |line: &str, kws: &str, src: Value| {
        changed(THOR, |r| {
            (r["source"]["oracle_text"], r["source"]["keywords"]) = (json!(line), src);
            r["faces"][0]["result"]["lines"][0]["text"] = json!(line);
            r["faces"][0]["result"]["abilities"][0]["keywords"] = j(kws);
        })
    };
    let pr = reword(
        "Protection from each color, prowess",
        r#"[{"keyword":"protection","from":[{"scope":"all-colors"}]},{"keyword":"prowess"}]"#,
        json!(["Prowess", "Protection"]),
    );
    let pd = lc(&pr).unwrap();
    assert!((pd.keywords.len(), pd.triggered.len()) == (5, 1));
    assert!(
        err_r(&reword(
            "Prowess's",
            r#"[{"keyword":"prowess"}]"#,
            json!(["Prowess"])
        )) == KW_ERR
    );
    let m2 = retext(MARSH, "This land enters tapped.", "Prowess, prowess");
    assert!(err_r(&m2) == "keyword:triggered:printed_instances");
    let fly: Vec<ast::Ability> =
        ast::decode_abilities_str(r#"[{"kind":"keywords","keywords":[{"keyword":"flying"}]}]"#)
            .unwrap();
    let e = keywords::triggered_instances_printed(
        &["Other Allies you control have menace and prowess.".into()],
        &fly,
    );
    assert!(e.unwrap_err().reason == "keyword:triggered:printed_instances");

    for (kind, s, ok) in [
        (CardKind::Artifact, r#"{"keyword":"prowess"}"#, false),
        (
            CardKind::Artifact,
            r#"{"keyword":"afterlife","amount":1}"#,
            true,
        ),
        (
            CardKind::Instant,
            r#"{"keyword":"soulshift","amount":2}"#,
            false,
        ),
    ] {
        let mut k = ast::decode_keyword_instance_str(s).unwrap();
        keywords::admit(&mut k).unwrap();
        let h = keywords::Holder::of(&Card {
            kind,
            additional_types: &[],
            subtypes: &[],
            door: None,
        });
        assert!(keywords::triggered(h, &k, 0).is_ok() == ok);
    }

    let night = fx!("feb244f8-bcb1-44cf-9940-2719221a7309");
    let (res, tr) = crate::reference_trace::traced_record(|| lc(night));
    assert!(res.is_ok() && tr.proved_account.is_some());
    let l0 = changed(night, |r| {
        r["faces"][0]["result"]["lines"][0]["text"] = json!("Deathtouch")
    });
    assert!(lc(&l0).unwrap_err().path == "lines");
    assert!(err_r(&retext(night, "Flying", "Deathtouch")) == KW_ERR);
}

#[test]
fn unlowered_mirror_and_ast_local_accounts() {
    assert!(
        code(fx!("16de96d0-a58e-42a7-9a13-45358542a246"))
            == "operand:filter:characteristic_relations"
    );
    assert!(
        code(fx!("3fad7072-21e3-446e-a28f-615038c8bfea")) == "trigger:put-into-graveyard:grouping"
    );
    let spike = fx!("5b147eab-39dd-4c2a-8f59-d778037788aa");
    let anim = fx!("4acacdd2-a736-43a2-ad67-891b9bd124f8");
    for raw in [
        spike,
        anim,
        fx!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"),
        fx!("8b983a46-580f-4a94-8ef3-5253e503148e"),
    ] {
        lc(raw).unwrap();
    }
    for row in [
        r#"0|2|/costs/0/counter|"any"|cost:source_counter_removal_of_any_counter_kind"#,
        r#"1|0|/effects/0/steps/0/spec/inAddition|"types"|verb:become:type_operation"#,
    ] {
        let (ci, rest) = row.split_once('|').unwrap();
        let (spec, exp) = rest.rsplit_once('|').unwrap();
        assert!(code(&patch(if ci == "0" { spike } else { anim }, spec)) == exp);
    }
    for (ed, reason) in [
        (
            changed(ATT, |r| r["source"]["type_line"] = json!("Instant")),
            "account:other:context",
        ),
        (
            patch(ATT, "0|/effects/0/steps/0/unvocabulary|1"),
            "account:face:abilities",
        ),
    ] {
        let (res, tr) = crate::reference_trace::traced_record(|| lc(&ed));
        let f = res.unwrap_err();
        assert!(
            (
                f.path.as_str(),
                f.reason.as_str(),
                tr.proved_account.is_none()
            ) == ("account", reason, true)
        );
    }
}

#[test]
fn turn_history_condition_sites_and_resolving_life_gain() {
    let drudge = fx!("1c6a0d19-c7dd-4353-95ad-dfdef2d5d2d9");
    let anim = fx!("6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4");
    let fort = fx!("027dd013-baa7-4111-b3c9-f4d1414e9c45");
    let cs =
        &j(drudge)["faces"][0]["result"]["abilities"][0]["effects"][0]["condition"]["conditions"];
    let (cast, act) = (cs[0].clone(), cs[1].clone());
    let mut cast_any = cast.clone();
    cast_any.as_object_mut().unwrap().remove("from");
    let mut draw = act.clone();
    draw["action"] = json!({"action": "draw"});
    let ok = |raw, pfx, c: &Value| lc(&patch(raw, &format!("{pfx}|{c}"))).is_ok();
    for (c, res, sh) in [
        (cast, true, false),
        (act, true, false),
        (cast_any, false, true),
        (draw, false, true),
    ] {
        let iv = events::intervening(
            &ast::decode_condition_value(c.clone()).unwrap(),
            &EventPattern::self_enters(),
            None,
        );
        assert!(ok(drudge, "0|/effects/0/condition", &c) == res && iv.is_ok() == sh);
        assert!(
            read_rest(Some(json!({"restriction":"condition","condition":c})), true).is_ok() == sh
        );
        assert!(!ok(anim, "0|/effects/0/steps/0/duration/condition", &c));
        // CR 611.3a: a static reads your sampled turn counts on each check.
        assert!(
            ok(REGENT, "1|/effect/condition", &c) == sh && !ok(fort, "0|/effect/condition", &c)
        );
    }

    let gained = |minimum: i64| {
        kir::HistoryQuery {
            aggregate: kir::HistoryAggregate::Sum {
                field: kir::HistoryField::Amount {},
            },
            ..kir::HistoryQuery::count(
                kir::HistoryWindow::Turn,
                kir::HistoryEvent::Life { gain: true },
                kir::HistoryPlayer::Controller,
            )
        }
        .compare(kir::Cmp::AtLeast, minimum.into())
    };
    for (raw, minimum, intervening) in [
        (fx!("b1c8fddb-d686-4b4a-8aff-d79ea747801c"), 1, None),
        (
            fx!("d6cba688-faff-4d9f-8148-37d389fa5fb3"),
            7,
            Some(gained(1)),
        ),
    ] {
        let definition = lc(raw).unwrap();
        let [trigger] = definition.triggered.as_slice() else {
            panic!("expected one trigger");
        };
        assert_eq!(trigger.condition.intervening_if(), intervening.as_ref());
        let [target] = trigger.program.targets.as_slice() else {
            panic!("expected one announced target");
        };
        assert_eq!(target.slot, 0);
        let kir::Node::If {
            condition,
            then,
            otherwise: Some(otherwise),
        } = node0(&trigger.program)
        else {
            panic!("expected the two return branches");
        };
        assert_eq!(condition, &gained(minimum));
        let kir::Node::Do(kir::Verb::Move {
            what,
            to: kir::Destination::Battlefield { tapped: false, .. },
        }) = then.as_ref()
        else {
            panic!("expected return to the battlefield: {then:?}");
        };
        assert_eq!(what, &SetExpr::target(0));
        assert_eq!(
            otherwise.as_ref(),
            &kir::Node::Do(kir::Verb::Move {
                what: SetExpr::target(0),
                to: kir::Destination::OwnerHand,
            })
        );
    }
}

#[test]
fn delayed_and_reflexive_triggers() {
    let tok = j(
        r#"{"effect":"create-token","count":{"amount":"fixed","value":2},"token":{"predefined":"Treasure"}}"#,
    );
    let del = j(
        r#"{"effect":"create-delayed-trigger","trigger":{"trigger":"phase-in-turn","phase":"upkeep","turn":{"turn":"next"}},"occurrence":"next","nextOnly":true,"targets":"enclosing-ability","effects":[{"steps":[{"effect":"draw","who":{"player":"you"},"amount":{"amount":"fixed","value":1}}]}]}"#,
    );
    let lower_del = |d: &Value| {
        let mut p = SpellProgram::instructions(SpellTiming::Instant);
        let s = ast::decode_sentence_value(json!({"steps": [&tok, d]})).unwrap();
        direct_sentence(&s)?;
        append_effects(
            &mut p,
            &[s],
            3,
            &mut BTreeMap::new(),
            Context::Spell,
            Scope::default(),
            &vars::VarIds::default(),
        )?;
        Ok::<_, Failure>(p.instructions)
    };
    let insts = lower_del(&del).unwrap();
    assert!(insts.len() == 2);
    has(&dbg(&insts), "Treasure|Delayed|Upkeep|Draw|source_block: 3");
    for row in [
        r#"/occurrence|"each"|occurrence"#,
        "/nextOnly||nextOnly",
        r#"/trigger/turn/whose|{"player":"you"}|trigger"#,
        r#"/triggerTargets|"enclosing-ability"|triggerTargets"#,
    ] {
        let p: Vec<_> = row.split('|').collect();
        let mut bad = del.clone();
        set_ptr(&mut bad, p[0], (!p[1].is_empty()).then(|| j(p[1])));
        assert!(
            lower_del(&bad).unwrap_err().reason == format!("verb:create-delayed-trigger:{}", p[2])
        );
    }
    let mut unp = del;
    set_ptr(
        &mut unp,
        "/trigger",
        Some(j(
            r#"{"trigger":"phase","phase":"end-step","whose":"each-player"}"#,
        )),
    );
    set_ptr(
        &mut unp,
        "/effects/0/steps/0",
        Some(j(
            r#"{"effect":"move-zone","what":{"ref":"that","filter":{"cls":"card"}},"to":{"zone":"battlefield"},"controller":"owner"}"#,
        )),
    );
    assert!(lower_del(&unp).unwrap_err().reason == "verb:create-delayed-trigger:unproved_capture");

    let def = lowered_fixture(SPARK);
    has(
        &dbg(def.triggered[0].program.instructions.last().unwrap()),
        "IfPays|required: false|Reflexive|Paid|AnyDamageTarget|Damage|Source",
    );
    let abs = j(SPARK)["faces"][0]["result"]["abilities"]
        .as_array()
        .unwrap()
        .clone();
    let idx = abs.iter().position(|a| a["kind"] == "triggered").unwrap();
    let ast::Effect::CreateReflexiveTrigger(rt) =
        serde_json::from_value(abs[idx]["effects"][1]["steps"][0].clone()).unwrap()
    else {
        panic!()
    };
    assert!(
        resolution_triggers::reflexive_actor(&rt, Context::Spell)
            .unwrap_err()
            .reason
            == "verb:create-reflexive-trigger:spell_source"
    );
    assert!(
        reject_reason(&patch(
            SPARK,
            &format!("{idx}|/effects/1/steps/0/event/performed|false")
        )) == "verb:create-reflexive-trigger:preceding_action"
    );
    assert!(
        reject_reason(&patch(
            SPARK,
            &format!("{idx}|/effects/0/steps/0/times|null")
        )) == "operand:ast:null:times"
    );
}

#[test]
fn trigger_dispatch_subjects_intervening_and_rejections() {
    let cond = |raw: &str| lc(raw).unwrap().triggered[0].condition.clone();
    let cond_ed = |ed: &EditedSource| lc(ed).unwrap().triggered[0].condition.clone();
    let fail = |ed: &EditedSource| {
        let f = lc(ed).unwrap_err();
        (f.path, f.reason)
    };
    let casts = |cmp, v| {
        kir::HistoryQuery::casts(
            kir::HistoryWindow::Turn,
            kir::HistoryPlayer::Controller,
            kir::HistoryCast::default(),
        )
        .compare(cmp, v)
    };

    let aura = fx!("cf0936ea-2741-43a4-ad6a-a1258b54945b");
    let crawl = fx!("2876e74f-a242-4995-9702-0b737a1ab67a");
    let elder = fx!("60e3ccf2-63f5-4435-a752-1d82fefb55d7");
    let mine = fx!("d26b27db-a567-4631-b4b6-7294222fbdd1");
    let amb = fx!("4d67357c-5939-45c8-a656-aaf76728a5a6");
    let cut = fx!("76b003e0-15af-4f22-bdf2-1ade5430964a");
    let trap = fx!("5b0a4530-6e19-41a2-9ea6-e4c8cf85b6c4");

    assert!(cond(MARSH).event() == Some(&EventPattern::self_enters()));
    assert!(cond(aura).event() == Some(&EventPattern::self_dies()));
    for (raw, needle) in [
        (fx!("65986c1b-8e51-4604-b685-d82fa7d1263a"), "AttachedTo"),
        (ATT, "IsNot { object: Source }"),
        (
            fx!("419f4648-2ace-4bd4-9ae4-8d456688c089"),
            "Dies { object: Pred([Type { kind: Creature }]) }",
        ),
        (crawl, "Draws { player: Is { who: Controller"),
        (
            fx!("95e94dea-5ac0-4d6f-adec-ca147aee861f"),
            "GainsLife { player: Is { who: Controller",
        ),
        (fx!("a9530416-d5fb-4ddd-ae6f-0eefb9f276c5"), "kind: Spell }"),
        (cut, "AnyOf"),
    ] {
        let c = cond(raw);
        assert!(dbg(c.event()).contains(needle) && c.intervening_if().is_none());
    }
    assert!(
        dbg(cond(fx!("322f44f0-e6da-4ee0-b474-e7d5e9a461c5"))).contains("once_each_turn: true")
    );
    assert!(
        dbg(cond(fx!("2f6e9ab8-6951-4c5f-bcde-0e96e0fe87f2")).event()).contains("by: Source")
    );
    assert!(matches!(
        cond(elder).intervening_if(),
        Some(kir::Cond::Exists { .. })
    ));
    assert!(
        dbg(cond(fx!("009a399b-c78e-475b-8bc3-7db2afc9d676")).intervening_if()).contains("History")
    );
    assert!(dbg(cond(mine).intervening_if()).contains("Untapped"));
    assert!(cond(amb).intervening_if() == Some(&casts(kir::Cmp::Exactly, 0.into())));
    assert!(err_r(trap) == "trigger:occurrence:becomes_target");

    let ps = [ATT, crawl, trap, cut, mine];
    for row in [
        "0|0|/trigger/what/filter/other||!IsNot",
        r#"1|1|/trigger/who|{"player":"an-opponent"}|Opponents"#,
        "2|1|/trigger/occurrence||SpellOrAbility",
        "3|0|/trigger/events/1/what/filter/other||!IsNot",
        "3|0|/trigger/events/1/what/filter/nonToken|true|NotToken",
        r#"4|0|/condition/status|"tapped"|Tapped"#,
    ] {
        let (ci, rest) = row.split_once('|').unwrap();
        let (spec, want) = rest.rsplit_once('|').unwrap();
        let s = dbg(cond_ed(&patch(ps[ci.parse::<usize>().unwrap()], spec)));
        if let Some(w) = want.strip_prefix('!') {
            assert!(!s.contains(w));
        } else {
            assert!(s.contains(want));
        }
    }
    let pos_amb = changed(amb, |r| {
        let a = &mut r["faces"][0]["result"]["abilities"][2];
        a["condition"] = a["condition"]["of"].clone();
    });
    assert!(cond_ed(&pos_amb).intervening_if() == Some(&casts(kir::Cmp::AtLeast, 1.into())));

    // CR 506.5: a defender restriction cannot be discarded by either attack row.
    let altar = fx!("51d7bd70-0874-41d4-94bc-c3e14c968668");
    assert!(
        lc(&patch(
            altar,
            r#"0|/trigger/whom|[{"player":"an-opponent"}]"#
        ))
        .is_err()
    );
    let cs = [MARSH, aura, mine, elder];
    for row in [
        r#"0|1|/trigger/from|{"zone":"hand"}|abilities.trigger|trigger:enters:from"#,
        r#"1|1|/trigger/what/noun|"artifact"|account|account:ref:source-noun"#,
        r#"2|0|/condition/status|"flipped"|abilities.condition|intervening_if:status"#,
        "3|0|/condition/what/count/value|2|abilities.condition|intervening_if:control",
    ] {
        let p: Vec<_> = row.split('|').collect();
        let ed = patch(
            cs[p[0].parse::<usize>().unwrap()],
            &format!("{}|{}|{}", p[1], p[2], p[3]),
        );
        assert!(fail(&ed) == (p[4].into(), p[5].into()));
    }
}

#[test]
fn library_prefix_revealed_otherwise_shuffle_replacement_coin_flip_and_keyword_counts() {
    let libs = [
        fx!("1983478a-cedb-4053-adab-ac5f1a163296"),
        fx!("2251e34e-4ce8-4452-9dc6-d8cce8583996"),
        fx!("a89ebf63-63c9-42cd-98b4-ec852cd9b0a8"),
    ];
    for (i, want) in [
        "Private|count: 4, until: None|OwnerHand|OwnerLibraryBottom|Quantity(0)|Quantity(1)",
        "Private|count: 5, until: None|OwnerHand|OwnerLibraryBottom|Quantity(2)",
        "Public|count: 5, until: None|OwnerHand|OwnerGraveyard|Quantity(0)|Quantity(1)",
    ]
    .into_iter()
    .enumerate()
    {
        let d = lowered_fixture(libs[i]);
        let p = d
            .spell_programs()
            .chain(d.triggered.iter().map(|t| &t.program))
            .find(|p| !p.instructions.is_empty())
            .unwrap();
        let s = dbg(node0(p));
        assert!(!s.contains("Optional"));
        has(&s, want);
    }
    let oracle = fx!("69fd4ddf-9ed8-4c56-bef3-9944daf05e4f");
    has(
        &dbg(node0(&lowered_fixture(oracle).triggered[0].program)),
        "Public|Battlefield|OwnerHand",
    );
    for spec in [
        r#"0|/effects/1/otherwise/on|"condition-true""#,
        r#"0|/effects/1/otherwise/steps/0/to/owner|"their""#,
        r#"0|/effects/1/otherwise/steps/0/to/zone|"exile""#,
        "0|/effects/1/otherwise/steps/0/optional|true",
        r#"0|/effects/1/otherwise/steps/0/who|{"player":"opponent"}"#,
    ] {
        assert!(lc(&patch(oracle, spec)).is_err());
    }

    let rem = fx!("296c4d2b-e41c-416b-807e-5b4db638ec57");
    let (res, typed) = accounted(rem, 0, None).unwrap();
    let _refs = crate::references::install(&typed, res.block_refs(0).unwrap());
    let ast::Ability::Spell(spell) = &typed else {
        panic!()
    };
    let effs = j(rem)["faces"][0]["result"]["abilities"][0]["effects"]
        .as_array()
        .unwrap()
        .clone();
    let shuf = |chg: Option<(&str, &str)>, ann: Option<&str>| {
        let mut cp = effs.clone();
        if let Some((ptr, val)) = chg {
            set_ptr(&mut cp[0]["steps"][0], ptr, Some(j(val)));
        }
        let s = cp
            .iter()
            .map(|v| ast::decode_sentence_value(v.clone()).unwrap())
            .collect();
        let copied = crate::references::copied_sentences(&spell.effects, s);
        let mut p = SpellProgram::instructions(SpellTiming::MainPhase);
        let mut sl = BTreeMap::new();
        if let Some(sel) = ann {
            crate::operands::bind_target(&mut p, &mut sl, sel, TargetDomain::AnyPlayer)?;
        }
        append_effects(
            &mut p,
            &copied,
            0,
            &mut sl,
            Context::Spell,
            Scope::default(),
            &vars::VarIds::default(),
        )?;
        Ok::<_, Failure>(p)
    };
    let prog = shuf(None, None).unwrap();
    assert!(prog.targets.len() == 1 && prog.targets[0].domain == TargetDomain::AnyPlayer);
    assert_eq!(
        prog.instructions,
        [Instruction::act(
            kir::Verb::Move {
                what: kir::SetExpr::Matching {
                    zone: kir::ZoneExpr::Graveyard {
                        of: PlayerExpr::target(0)
                    },
                    filter: kir::Pred::default(),
                },
                to: kir::Destination::OwnerLibraryShuffled,
            },
            0,
        )]
    );
    for row in [
        r#"1|/who/selectionId|"another:0""#,
        r#"0|/what/0/owner|{"player":"that-player"}"#,
        r#"0|/library/owner|"your""#,
        r#"0|/who|{"player":"each-player"}"#,
        r#"0|/what|[{"ref":"zone-cards","zone":"graveyard","owner":{"player":"they"}},{"ref":"zone-cards","zone":"hand","owner":{"player":"they"}}]"#,
        r#"0|/what/0|{"ref":"target","filter":{"cls":"card","zone":{"zone":"graveyard","owner":"their"}},"count":{"amount":"fixed","value":3},"upTo":true,"selectionId":"line:0:6"}"#,
    ] {
        let p: Vec<_> = row.splitn(3, '|').collect();
        let f = shuf(Some((p[1], p[2])), (p[0] == "1").then_some("line:0:0")).unwrap_err();
        assert!(f.reason == "verb:shuffle-into-library:object_or_owner");
    }

    let coil = lowered_fixture(fx!("fa71db44-5181-4c51-8b24-7fbedf36e3ca"));
    let sp = coil.spell.as_ref().unwrap();
    let [t] = sp.targets.as_slice() else { panic!() };
    assert!(t.domain == TargetDomain::BattlefieldPermanent && !t.announcement.optional);
    assert!(
        coil.capabilities
            .contains(&Capability::ResolvedMoveReplacementV1)
    );
    assert!(
        matches!(sp.instructions.last().and_then(Instruction::verb), Some(Verb::InstallReplacement { rule, until: kir::Until::EndOfTurn }) if rule.battlefield_exile_target() == Some(t.slot))
    );

    let boom = fx!("85b8902f-2515-4ded-b28a-a83334f089f1");
    lc(boom).unwrap();
    assert!(err_r(&patch(boom, "0|/effects/0/steps/0/count/value|2")) == "verb:flip-coin:count");
    let f2 = patch(
        boom,
        r#"0|/effects/0/steps/0/who|{"player":"each-opponent"}"#,
    );
    assert!(err_r(&f2) == "verb:flip-coin:flipper");
    for (rv, exp) in [
        (Some("heads"), "verb:flip-coin:mixed_outcomes"),
        (None, "verb:flip-coin:repeated_outcome"),
    ] {
        let ed = changed(boom, |r| {
            let os = r["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]["outcomes"]
                .as_array_mut()
                .unwrap();
            let mut o = os[0].clone();
            if let Some(v) = rv {
                o["result"] = json!(v);
            }
            os.push(o);
        });
        assert!(err_r(&ed) == exp);
    }

    let wave = fx!("d1ec1e4e-faa6-4afc-9e00-a3327105c11b");
    let w = lc(wave).unwrap();
    let kir::Node::Seq(ns) = node0(&w.triggered[0].program) else {
        panic!()
    };
    assert!(ns.len() == 2 && ns.iter().all(|n| dbg(n).contains("Clue")));
    let ek = |act, v: i64| {
        changed(wave, |r| {
            let s = &mut r["faces"][0]["result"]["abilities"][1]["effects"][0]["steps"][0];
            (s["action"], s["times"]) = (json!(act), json!({"amount": "fixed", "value": v}));
        })
    };
    for (act, v, r) in [
        ("investigate", 1, "investigate:count"),
        ("proliferate", 1, "proliferate:count"),
        ("populate", 0, "populate:count"),
    ] {
        assert!(err_r(&ek(act, v)).contains(r));
    }
    for (act, n) in [("proliferate", 2), ("populate", 3)] {
        let low = lc(&ek(act, n as i64)).unwrap();
        let kir::Node::Seq(ns) = node0(&low.triggered[0].program) else {
            panic!()
        };
        assert!(
            ns.len() == n
                && ns
                    .iter()
                    .all(|x| matches!(x, kir::Node::Choose { .. }) && x == &ns[0])
        );
    }
}

/// CR 602.5d, 701.56a: isolate the pinned activation for this check
/// only. The unrelated attack scan must still refuse the whole card.
#[test]
fn repeated_time_travel_activation() {
    let raw = fx!("23af0a0a-1d12-47c7-b191-2bd3f84eea93");
    assert!(matches!(
        compile(CURRENT, raw),
        CompileResult::Unsupported { .. }
    ));
    let activation = edit_source(raw, |row| {
        let result = &mut row["faces"][0]["result"];
        for field in ["lines", "abilities"] {
            result[field].as_array_mut().unwrap().remove(0);
        }
        row["source"]["oracle_text"] = result["lines"][0]["text"].clone();
    });
    let CompileResult::Lowered { definition } = compile(CURRENT, &activation) else {
        panic!("{:?}", compile(CURRENT, &activation))
    };
    let ability = &definition.activated[0];
    assert_eq!(ability.program.timing, SpellTiming::MainPhase);
    let cost = ability.cost.mana_only().unwrap();
    assert!(cost.generic == Quantity::from(7) && cost.colored.is_empty());
    assert!(
        matches!(&ability.program.instructions[..], [Instruction::Kernel { node: kir::Node::Seq(actions), .. }] if actions.len() == 3 && actions.iter().all(|action| matches!(action, kir::Node::Choose { .. })))
    );
}

/// CR 106.6, 605.1a, 903.8: a spend rider keeps its boundaries, and an ability whose own effect
/// draws is no mana ability.
#[test]
fn spend_triggers_refuse_other_purchases_counts_and_own_draws() {
    let mut gilanra =
        j(fx!("4bda947d-493f-47a0-b0d2-516a6ef6b2c0"))["faces"][0]["result"]["abilities"][0].take();
    let draw = gilanra["effects"][0]["steps"][0]["riders"][0]["effects"][0].clone();
    gilanra["effects"].as_array_mut().unwrap().push(draw);
    assert!(!is_mana_activation(&serde_json::from_value(gilanra).unwrap()).unwrap());
    for row in [
        r#"spentOn|[{"use":"cast-commander","whose":{"player":"you"}},{"use":"activate"}]|mana-spent trigger: purchase"#,
        r#"effects/0/bindings/0/value/from/zone|"hand"|operand:amount:times_cast:scope"#,
        r#"effects/0/bindings/0/value/what|{"ref":"self"}|ref:self:unbound_source"#,
    ] {
        let (edit, want) = row.rsplit_once('|').unwrap();
        let spec = format!("1|/effects/0/steps/0/riders/0/{edit}");
        let study_hall = patch(fx!("eb735501-19e7-4910-aa6a-6667fff6f4e5"), &spec);
        assert_eq!(reject_reason(&study_hall), want);
    }
}

/// CR 702.51c: an effect can act on the creatures that convoked a spell, but
/// a number of them isn't read.
#[test]
fn convoking_creatures_are_not_counted() {
    let count = r#"{"amount":"count","of":{"types":["creature"],"relation":{"relation":"tapped-for-cost","action":"convoke","of":{"ref":"this","noun":"creature"}}}}"#;
    let loxodon = patch(
        fx!("d157a9df-59bc-40ad-b62b-43f973f14be1"),
        &format!("1|/effects/0/steps/0/count|{count}"),
    );
    assert_eq!(reject_reason(&loxodon), "operand:filter:relation");
}
