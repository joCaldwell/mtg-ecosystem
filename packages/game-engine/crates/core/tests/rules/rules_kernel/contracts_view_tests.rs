//! Unit tests moved from `mtg-contracts` and `mtg-view` so those libraries
//! compile once (`[lib] test = false`) while their tests build at opt-level 0.
use mtg_contracts::{
    ActivatedAbility, ActivationCost, CURRENT_IR_VERSION, Capability, CardKind, Catalog,
    Characteristics, Color, CostTerm, Definition, FunctioningZone, Instruction, ManaCost,
    ManaUnitRule, PermanentFilter, Quantity, RULES_EDITION, RULES_SHA256, Sha256Sink, SpellProgram,
    SpellTiming, TargetDomain, TargetSpec, TriggeredAbility, accepted_archives, accepted_manifest,
    accepted_provenance, bulk_catalog::*, canonical, catalog_schema, digest, engine_build_input,
    kir, sha256, strict_read, validate_header,
};
use mtg_view::{ManaPool, PayAnswer, only_spend, validate_selected_mana_cost};
use std::{collections::BTreeMap, sync::Arc};

#[path = "../../../../contracts/src/catalog_lookup_tests.rs"]
mod catalog_lookup_tests;

#[path = "../../../../contracts/src/schema_tests.rs"]
mod schema_tests;

#[path = "../../../../contracts/src/strict_io_tests.rs"]
mod strict_io_tests;

#[path = "../../../../contracts/src/kir_tests.rs"]
mod kir_tests;

#[test]
fn r7_header_pins_its_d0_baseline_and_carries_no_binder_summary() {
    let r7 = accepted_archives().unwrap().first().unwrap();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(&r7.manifest_file);
    let header = std::fs::read_to_string(path).unwrap();
    assert_eq!(accepted_manifest(&header).unwrap(), r7);
    assert!(accepted_provenance(
        &r7.manifest_sha256,
        &r7.parser_source_sha256
    ));
    assert!(!accepted_provenance(&r7.manifest_sha256, &"0".repeat(64)));
    assert!(accepted_manifest(&format!("{header}\n")).is_err());

    let m: serde_json::Value = strict_read(&header).unwrap();
    assert!(validate_header(&m, r7).is_ok());
    let bad_edits: [fn(&mut serde_json::Value); 6] = [
        |m| m["baseline"]["manifestSha256"] = "0".repeat(64).into(),
        |m| m["baseline"]["fileSha256"] = "0".repeat(64).into(),
        |m| m["baseline"]["cut"] = "unknown".into(),
        |m| m["cut"] = "unknown".into(),
        |m| m["legacy"] = serde_json::json!({}),
        |m| m["bindingSummary"] = serde_json::json!({}),
    ];
    for edit in bad_edits {
        let mut bad = m.clone();
        edit(&mut bad);
        assert!(validate_header(&bad, r7).is_err());
    }
}

#[test]
fn build_identity_covers_production_engine_source_only() {
    const CASES: &str = "1|Cargo.lock\n1|Cargo.toml\n1|rust-toolchain.toml\n1|packages/game-engine/crates/sim/src/new_module.rs\n1|packages/game-engine/crates/core/build.rs\n1|packages/game-engine/crates/core/src/engine/testing.rs\n1|packages/game-engine/crates/core/src/engine/attests.rs\n0|packages/game-engine/tests/fixtures/catalogs/base.json\n0|packages/game-server/src/main.rs\n0|packages/game-engine/crates/core/generated/export.rs\n0|packages/game-engine/crates/core/src/engine/tokens_tests.rs\n0|packages/game-engine/crates/core/src/engine/search/tests.rs\n0|packages/game-engine/crates/core/tests/rules/combat_adversarial.rs\n0|packages/game-engine/crates/core/examples/action_query_schema.rs\n0|packages/game-engine/crates/core/src/testkit.rs\n0|packages/game-engine/crates/witness/src/lib.rs\n0|packages/game-engine/crates/core-tests/src/lib.rs";
    for l in CASES.lines() {
        let (w, p) = l.split_once('|').unwrap();
        assert_eq!(engine_build_input(p), w == "1", "{p}");
    }
}

#[test]
fn stage1d_streaming_bulk_catalog_matches_canonical_bytes_and_digest() {
    let mut catalog = Catalog::read(include_str!(
        "../../../../../tests/fixtures/expected-match-ir.json"
    ))
    .unwrap();
    for count in [catalog.definitions.len(), 2, 0] {
        catalog.definitions.truncate(count);
        let expected = canonical(&catalog).unwrap();
        let mut bytes = Vec::new();
        write_catalog_canonical(&catalog, &mut bytes).unwrap();
        assert_eq!(bytes, expected.as_bytes());
        let validated = ValidatedCatalog::new(catalog.clone()).unwrap();
        assert_eq!(validated.digest(), sha256(&bytes));
        assert!(Arc::ptr_eq(
            &validated.shared_catalog(),
            &validated.clone().shared_catalog()
        ));
    }
}

#[test]
fn provenance_sidecar_detaches_source_text_and_rejects_tampering() {
    let full = Catalog::read(include_str!(
        "../../../../../tests/fixtures/expected-match-ir.json"
    ))
    .unwrap();
    let mut detached = full.clone();
    let sidecar = BulkProvenance::detach(&mut detached);
    let (mut catalog_bytes, mut sidecar_bytes) = (Vec::new(), Vec::new());
    write_detached_catalog_canonical(&full, &mut catalog_bytes).unwrap();
    write_provenance_canonical(&full, &mut sidecar_bytes).unwrap();
    assert_eq!(catalog_bytes, canonical(&detached).unwrap().as_bytes());
    assert_eq!(sidecar_bytes, canonical(&sidecar).unwrap().as_bytes());
    assert!(ValidatedCatalog::detached(detached.clone()).is_ok());
    assert!(ValidatedCatalog::detached(full.clone()).is_err());
    assert!(ValidatedCatalog::new(detached.clone()).is_err());
    let mut attached = detached.clone();
    sidecar.clone().attach(&mut attached).unwrap();
    assert_eq!(attached, full);
    let mut tampered = sidecar;
    tampered.definitions[0].source_json =
        tampered.definitions[0]
            .source_json
            .replacen("\"name\":\"", "\"name\":\"X", 1);
    let mut attached = detached;
    tampered.attach(&mut attached).unwrap();
    assert!(attached.validate().is_err());
}

#[test]
fn spell_payment_matches_any_complete_alternative() {
    let j = |s: &str| serde_json::from_str::<Characteristics>(s).unwrap();
    let sub: ManaUnitRule = serde_json::from_str(r#"{"permit":[{"purchase":"spell","filter":[{"atom":"any_of","alternatives":[[{"atom":"subtype","subtype":"Dwarf"}],[{"atom":"subtype","subtype":"Equipment"}]]}]}]}"#).unwrap();
    let mul: ManaUnitRule = serde_json::from_str(r#"{"permit":[{"purchase":"spell","filter":[{"atom":"any_of","alternatives":[[{"atom":"color","color":"W"},{"atom":"color","color":"U"}]]}]}]}"#).unwrap();
    let sp = |k, sub, cols| {
        j(&format!(
            r#"{{"kind":"{k}","subtypes":["{sub}"],"basic":false,"legendary":false,"mana_cost":{{"generic":"0","colored":[]}},"colors":{cols},"color_identity":[]}}"#
        ))
    };
    assert!(
        sub.permits_spell(&sp("creature", "Dwarf", r#"["R"]"#))
            && sub.permits_spell(&sp("artifact", "Equipment", "[]"))
    );
    assert!(!sub.permits_spell(&sp("creature", "Elf", r#"["G"]"#)));
    assert!(
        mul.permits_spell(&sp("creature", "Elf", r#"["W","U"]"#))
            && !mul.permits_spell(&sp("creature", "Dwarf", r#"["G"]"#))
    );
}

#[test]
fn quantity_halving_overflow_and_canonical_parsing() {
    let q = |s: &str| s.parse::<Quantity>().unwrap();
    for l in "0|0|0\n7|3|4\n-7|-4|-3\n9223372036854775807|4611686018427387903|4611686018427387904\n-9223372036854775808|-4611686018427387904|-4611686018427387904\n18446744073709551617|9223372036854775808|9223372036854775809\n-18446744073709551617|-9223372036854775809|-9223372036854775808".lines() {
        let p: Vec<_> = l.split('|').collect();
        assert!(q(p[0]).halved(false) == q(p[1]) && q(p[0]).halved(true) == q(p[2]));
    }
    #[allow(clippy::type_complexity)]
    let ops: [(fn(&mut Quantity, &Quantity), i64, i64, &str); 4] = [
        (Quantity::add, i64::MAX, 1, "9223372036854775808"),
        (Quantity::subtract, i64::MIN, 1, "-9223372036854775809"),
        (Quantity::multiply, i64::MIN, -1, "9223372036854775808"),
        (
            Quantity::multiply,
            i64::MAX,
            i64::MAX,
            "85070591730234615847396907784232501249",
        ),
    ];
    for (f, a, b, want) in ops {
        let mut v = Quantity::from(a);
        f(&mut v, &Quantity::from(b));
        assert!(v.is_big() && v.to_string() == want);
    }
    assert!(serde_json::from_str::<Quantity>("1").is_err());
    for bad in ["01", "-0", "+1", " 1", "1_0", "+9223372036854775808"] {
        assert!(
            bad.parse::<Quantity>().is_err()
                && serde_json::from_str::<Quantity>(&format!("\"{bad}\"")).is_err()
        );
    }
}

#[test]
fn card_types_ir_version_and_incremental_sha256_match_contracts() {
    use std::io::Write;
    assert!(
        CardKind::CARD_TYPES
            .iter()
            .enumerate()
            .all(|(i, k)| k.card_type_index() == i)
    );
    let listed = serde_json::to_value(schemars::schema_for!(CardKind)).unwrap()["enum"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(listed, CardKind::CARD_TYPES.len());
    assert_eq!(
        catalog_schema()["properties"]["schema_version"]["const"],
        CURRENT_IR_VERSION
    );
    assert_eq!(
        serde_json::to_value(schemars::schema_for!(Catalog)).unwrap()["properties"]["schema_version"]
            ["const"],
        CURRENT_IR_VERSION
    );
    for v in [0, CURRENT_IR_VERSION, 2] {
        let c = Catalog {
            schema_version: v,
            rules_edition: RULES_EDITION.into(),
            rules_sha256: RULES_SHA256.into(),
            definitions: vec![],
        };
        assert_eq!(c.validate().is_ok(), v == CURRENT_IR_VERSION);
    }
    assert_eq!(Sha256Sink::new().finalize_hex(), sha256(b""));
    let bytes = "前半🦀\n\"quoted\"\\suffix".repeat(5).into_bytes();
    let exp = sha256(&bytes);
    for w in [1, 63, 64, 65] {
        let mut s = Sha256Sink::default();
        assert_eq!(s.write(&[]).unwrap(), 0);
        bytes.chunks(w).for_each(|c| s.write_all(c).unwrap());
        s.flush().unwrap();
        assert_eq!(s.finalize_hex(), exp);
    }
    let val = serde_json::json!({"z":["é\u{0301}","🦀"],"a":{"q":Quantity::from(-2),"n":null}});
    let mut s = Sha256Sink::new();
    serde_json::to_writer(&mut s, &val).unwrap();
    assert_eq!(s.finalize_hex(), digest(&val).unwrap());
}

#[test]
fn mana_abilities_composed_definitions_and_target_groups_validate() {
    fn j<T: serde::de::DeserializeOwned>(s: &str) -> T {
        serde_json::from_str(s).unwrap()
    }
    fn prog(i: Vec<Instruction>, t: Vec<TargetSpec>) -> SpellProgram {
        let mut p = SpellProgram::instructions(SpellTiming::Instant);
        (p.instructions, p.targets) = (i, t);
        p
    }
    fn inst(v: &str) -> Instruction {
        Instruction::act(j(v), 0)
    }
    fn admit(p: &SpellProgram, x: bool) -> Result<(), String> {
        kir::check_executes_program(p, kir::Context::Spell, FunctioningZone::Stack, None, x)
    }
    let cat = Catalog::read(include_str!(
        "../../../../../tests/fixtures/expected-ir.json"
    ));
    let mut base = cat
        .unwrap()
        .definitions
        .into_iter()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
    base.source_labels = None;
    let with = |f: &dyn Fn(&mut Definition)| {
        let mut d = base.clone();
        f(&mut d);
        d.capabilities = d.requirements();
        d
    };
    let mana = |s: &str| with(&|d| d.mana_abilities.push(j(s)));
    let fix = mana(
        r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"fixed","symbols":["G"]},"source_block":0}"#,
    );
    let pain = mana(
        r#"{"costs":[{"term":"tap_source"},{"term":"pay_life","amount":"1"}],"production":{"mana":"choose","colors":["G","U"],"amount":{"amount":"fixed","value":"1"}},"riders":[{"do":{"verb":"damage","source":{"ref":"source"},"hits":[{"to":[{"to":"ref","who":{"ref":"controller","role":"ability_controller"}}],"amount":{"amount":"fixed","value":"1"}}]}}],"source_block":0}"#,
    );
    fix.validate().unwrap();
    pain.validate().unwrap();
    assert_eq!(
        kir::mana_ability_tiers(&fix.mana_abilities[0]).unwrap(),
        kir::Tiers::ALL
    );
    assert_eq!(
        kir::mana_ability_tiers(&pain.mana_abilities[0]).unwrap(),
        kir::Tiers::EXECUTES
    );
    assert_eq!(kir::definition_tiers(&pain).unwrap(), kir::Tiers::EXECUTES);
    let bad_r = r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"fixed","symbols":["G"]},"riders":[{"do":{"verb":"gain_life","player":{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}},"amount":{"amount":"fixed","value":"1"}}}],"source_block":0}"#;
    let bad_c = r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"choose","colors":["G"],"amount":{"amount":"fixed","value":"1"}},"source_block":0}"#;
    assert!(
        mana(bad_r)
            .validate()
            .unwrap_err()
            .contains("cell:mana:rider")
    );
    assert!(mana(bad_c).validate().is_err());
    // An immediate color bundle cannot depend on its payment tap.
    assert!(mana(r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"each_color_among","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"untapped"}]}},"source_block":0}"#).validate().is_err());

    let ab_raw = r#"{"functioning_zone":"battlefield","cost":[{"term":"tap_source"}],"program":{"timing":"instant","resolution":"instructions","functioning_zone":"stack","targets":[],"instructions":[]}}"#;
    let ab = |cost: ActivationCost<kir::Amount>, program: SpellProgram| {
        let mut a: ActivatedAbility = j(ab_raw);
        (a.cost, a.program) = (cost, program);
        a
    };
    let add_ab = |c: ActivationCost<kir::Amount>, i: Vec<Instruction>, t: Vec<TargetSpec>| {
        with(&|d| d.activated.push(ab(c.clone(), prog(i.clone(), t.clone()))))
    };
    let tap = || ActivationCost(vec![CostTerm::TapSource]);
    let pay1: ActivationCost<kir::Amount> =
        j(r#"[{"term":"mana","cost":{"generic":"1","colored":[]}}]"#);
    let gain_op = r#"{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"amount":{"amount":"fixed","value":"2"}}"#;
    let valid = add_ab(tap(), vec![inst(gain_op)], vec![]);
    valid.validate().unwrap();
    assert!(valid.capabilities.contains(&Capability::ComposedAbilityV1));
    let draw_x = r#"{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"var","of":{"ref":"announced_x"}}}"#;
    assert!(
        add_ab(tap(), vec![inst(draw_x)], vec![])
            .validate()
            .is_err()
    );
    let edits: [fn(&mut Definition); 5] = [
        |d| d.characteristics.subtypes = vec!["Aura".into()],
        |d| d.characteristics.basic = true,
        |d| _ = d.capabilities.remove(&Capability::ComposedAbilityV1),
        |d| _ = d.capabilities.insert(Capability::SagaV1),
        |d| d.provenance.abilities_json.push(' '),
    ];
    for edit in edits {
        let mut b = valid.clone();
        edit(&mut b);
        assert!(b.validate().is_err());
    }
    let dmg = inst(
        r#"{"verb":"damage","source":{"ref":"source"},"hits":[{"to":[{"to":"ref","who":{"ref":"target","slot":0}}],"amount":{"amount":"fixed","value":"1"}}]}"#,
    );
    let ctr = inst(r#"{"verb":"counter","what":{"ref":"target","slot":0}}"#);
    let tr_raw = r#"{"functioning_zone":"battlefield","condition":{"event":{"pattern":{"event":"enters","object":[{"atom":"is","object":{"ref":"source"}}]}}},"program":{"timing":"instant","resolution":"instructions","functioning_zone":"stack","targets":[],"instructions":[]}}"#;
    for (dom, op) in [
        (TargetDomain::AnyDamageTarget, dmg.clone()),
        (TargetDomain::stack_spells(), ctr),
    ] {
        let ts = vec![TargetSpec::new(0, "line:0:1", dom)];
        for c in [tap(), pay1.clone()] {
            add_ab(c, vec![op.clone()], ts.clone()).validate().unwrap();
        }
        let mut tr: TriggeredAbility = j(tr_raw);
        tr.program = prog(vec![op], ts);
        with(&|d| d.triggered.push(tr.clone())).validate().unwrap();
    }
    let gain = inst(
        r#"{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"2"}}"#,
    );
    let t0 = TargetSpec::new(0, "line:0:1", TargetDomain::AnyDamageTarget);
    let mut p = prog(vec![dmg], vec![t0.clone()]);
    admit(&p, false).unwrap();
    p.targets.clear();
    assert!(admit(&p, false).is_err());
    (p.targets, p.instructions) = (vec![t0], vec![gain]);
    assert!(admit(&p, false).is_err());

    let grp = |d: TargetDomain| {
        vec![
            TargetSpec::new(0, "line:0:1", d.clone()),
            TargetSpec::new(1, "line:0:1/1", d),
        ]
    };
    let cf = PermanentFilter::any().with_types([CardKind::Creature]);
    let cr: Vec<_> = grp(TargetDomain::BattlefieldPermanent)
        .into_iter()
        .map(|t| t.with_filter(cf.clone()))
        .collect();
    let batch = inst(r#"{"verb":"destroy","what":{"set":"targets","slots":[0,1]}}"#);
    let bp = prog(vec![batch.clone()], cr.clone());
    assert!(bp.target_group() == Some(2) && admit(&bp, false).is_ok());
    let seq_ops = |raw: &str| {
        let s = raw
            .replace("$P0", r#"{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"fixed","value":"1"}}]}}"#)
            .replace("$P1", r#"{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"fixed","value":"1"}}]}}"#);
        s.split(';')
            .map(|x| Instruction::Kernel {
                node: j(x),
                source_block: 0,
            })
            .collect::<Vec<_>>()
    };
    const GROUPS: &str = r#"
ok|$P0;$P1
ok|{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":0},"stat":"power"}]}}]}};{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":1},"stat":"power"}]}}]}}
err|{"seq":[{"do":{"verb":"destroy","what":{"set":"targets","slots":[0,1]}}},{"do":{"verb":"tap","what":{"set":"targets","slots":[0,1]}}}]}
err|{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":0}}}};{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":1}}}}
err|$P0;$P1;$P0
err|$P0;{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":1}}}}
err|{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":0},"stat":"power"}]}}]}};{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":0},"stat":"power"}]}}]}}
err|{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"half","of":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"round_up":false}}]}};{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"half","of":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"round_up":false}}]}}
"#;
    for l in GROUPS.lines().filter(|l| !l.is_empty()) {
        let (w, raw) = l.split_once('|').unwrap();
        assert_eq!(
            admit(&prog(seq_ops(raw), cr.clone()), false).is_ok(),
            w == "ok",
            "{l}"
        );
    }
    let gy = seq_ops(
        r#"{"do":{"verb":"move","what":{"set":"one","object":{"ref":"target","slot":0}},"to":{"to":"battlefield","controller":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}}};{"do":{"verb":"move","what":{"set":"one","object":{"ref":"target","slot":1}},"to":{"to":"battlefield","controller":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}}}"#,
    );
    let gy_t = grp(TargetDomain::OwnGraveyardCreatureCard);
    assert!(admit(&prog(gy, gy_t), false).is_err());
    let mut split = cr.clone();
    split[1].selection_id = "line:0:9/1".into();
    assert!(admit(&prog(vec![batch], split), false).is_err());
    let d0 = inst(r#"{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":0}}}"#);
    let mut var = prog(vec![d0], vec![cr[0].clone()]);
    var.variable_target_count = Some(kir::VariableTargetCount::X);
    let e1 = admit(&var, false).unwrap_err();
    let e2 = admit(&var, true).unwrap_err();
    assert!(e1.contains("variable_group_requires_announced_x"));
    assert!(e2.contains("variable_count_requires_one_batch_occurrence"));
    var.instructions = vec![inst(
        r#"{"verb":"destroy","what":{"set":"targets","slots":[0]}}"#,
    )];
    admit(&var, true).unwrap();
    let mut unbound = var.clone();
    unbound.targets[0].filter.as_mut().unwrap().predicate =
        Some(kir::Pred(vec![kir::Atom::ControlledBy {
            player: kir::PlayerExpr::Is {
                who: kir::Ref::PickPlayer,
            },
        }]));
    assert!(admit(&unbound, true).is_err());
    var.targets.push(cr[1].clone());
    assert!(admit(&var, true).is_err());
}

#[test]
fn exact_spending_rejects_overpayment() {
    let cost = ManaCost {
        generic: 1.into(),
        colored: vec![],
    };
    assert!(validate_selected_mana_cost(&cost, &BTreeMap::from([(Color::G, 2.into())])).is_err());
}

#[test]
fn spend_is_forced_only_without_a_choice() {
    let spend = |generic: i64, pool: &[(Color, i64)]| {
        let cost = ManaCost {
            generic: generic.into(),
            colored: vec![Color::G],
        };
        let unrestricted = pool.iter().map(|(c, n)| (*c, Quantity::from(*n))).collect();
        let pool = ManaPool {
            unrestricted,
            restricted: vec![],
        };
        only_spend(&cost, &pool).map(|answer| match answer {
            PayAnswer::Spend { unrestricted } => unrestricted
                .into_iter()
                .map(|(c, n)| (c, n.to_usize().unwrap()))
                .collect::<Vec<_>>(),
            _ => unreachable!(),
        })
    };
    assert_eq!(
        spend(1, &[(Color::G, 1), (Color::U, 1)]),
        Some(vec![(Color::U, 1), (Color::G, 1)])
    );
    assert_eq!(spend(1, &[(Color::G, 3)]), Some(vec![(Color::G, 2)]));
    assert_eq!(
        spend(1, &[(Color::G, 1), (Color::U, 1), (Color::R, 1)]),
        None
    );
}
