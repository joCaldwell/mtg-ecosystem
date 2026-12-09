use super::tests::{
    accounted, card_fixture as fx, changed, edit_source, edited_card, reject_reason,
};
use super::*;
use crate::compile_frozen_witness as compile;
use crate::reference_trace::traced;
use crate::resolution::{RefEntry, ResolvedRef, ResolvedRefTarget};
use crate::tests::CURRENT;
use serde_json::{Value, json};

fn code(f: &Failure) -> String {
    crate::coverage::reason_code(&f.path, &f.reason, None)
}
fn dbg(v: impl std::fmt::Debug) -> String {
    format!("{v:?}")
}

#[test]
fn heroic_modal_graveyard_and_ambiguous_antecedents() {
    let (res, trace) = traced(|| {
        let (r, mut typed) = accounted(fx!("f9fd9b1c-4c00-4db7-bbfe-7fd5d8bb9258"), 1, None)?;
        let ast::Ability::Triggered(t) = &mut typed else {
            panic!()
        };
        let mods = t.trigger.take_modifiers(false);
        let _refs = crate::references::install(&typed, r.block_refs(1)?);
        let ast::Ability::Triggered(t) = &typed else {
            panic!()
        };
        direct_sentences(&t.effects)?;
        let c = Card {
            kind: CardKind::Creature,
            additional_types: &[],
            subtypes: &[],
        };
        trigger(
            &c,
            &t.trigger,
            &mods,
            TriggerBody::Effects(&t.effects),
            None,
            1,
            &VarIds::default(),
        )
    });
    let ab = res.unwrap();
    assert!(dbg(ab.condition.pattern()).contains("targets_source: true"));
    assert!(dbg(&trace).contains("word: \"it\", resolved: Source"));
    assert!(dbg(&ab.program.instructions[0]).contains("PlusOnePlusOne"));

    let (res, typed) = accounted(fx!("7fe5baab-b182-4cd9-bea5-912ce9b1464a"), 0, None).unwrap();
    let _refs = crate::references::install(&typed, res.block_refs(0).unwrap());
    let ast::Ability::Spell(sp) = &typed else {
        panic!()
    };
    let ast::Effect::Modal(m) = &sp.effects[0].steps[0] else {
        panic!()
    };
    let opt = &m.options[3].effects;
    let new_sel = || {
        let mut p = SpellProgram::instructions(SpellTiming::Instant);
        let d = TargetDomain::BattlefieldPermanent;
        bind_target(&mut p, &mut BTreeMap::new(), "line:1:8", d).unwrap();
        p
    };
    let mut sel = new_sel();
    let (low, tr) = traced(|| modal::append_mode(&mut sel, opt, 0, &VarIds::default()));
    low.unwrap();
    let sid = &sel.targets[1].selection_id;
    assert!(sel.targets.len() == 2 && dbg(&tr).contains(sid));
    assert!(dbg(sel.instructions.last()).contains("Stun"));
    let stun = crate::references::copied_sentences(&opt[1..], vec![opt[1].clone()]);
    let e = modal::append_mode(&mut new_sel(), &stun, 0, &VarIds::default()).unwrap_err();
    assert!(code(&e) == "operand:object:target:unbound");

    let lose: ast::Sentence = serde_json::from_str(r#"{"steps":[{"effect":"lose-life","who":{"player":"each-opponent"},"amount":{"amount":"fixed","value":2}}]}"#).unwrap();
    let gain: ast::Sentence = serde_json::from_str(r#"{"steps":[{"effect":"gain-life","who":{"player":"you"},"amount":{"amount":"event-quantity","event":"life-change","scope":"this-way","change":"lost"}}]}"#).unwrap();
    let mut p1 = SpellProgram::instructions(SpellTiming::Instant);
    modal::append_mode(&mut p1, std::slice::from_ref(&lose), 0, &VarIds::default()).unwrap();
    let e = modal::append_mode(&mut p1, std::slice::from_ref(&gain), 0, &VarIds::default())
        .unwrap_err();
    assert!(e.reason.contains("no dominating life-change projection"));
    let mut p2 = SpellProgram::instructions(SpellTiming::Instant);
    modal::append_mode(&mut p2, &[lose, gain], 0, &VarIds::default()).unwrap();
    let s2 = dbg(&p2.instructions);
    assert!(s2.contains("LoseLife") && s2.contains("GainLife"));

    let (CompileResult::Lowered { definition }, tr) =
        traced(|| compile(CURRENT, fx!("c0535854-e4e7-43e4-bc5c-7cc95fb17929")))
    else {
        panic!()
    };
    let prog = &definition.triggered.last().unwrap().program;
    let ps = dbg(&prog.instructions);
    assert!(prog.targets[0].domain == TargetDomain::OwnGraveyardCard);
    assert!(
        dbg(&tr).contains("line:1:6") && ps.contains("Battlefield") && ps.contains("OwnerHand")
    );
    let amb = accounted(fx!("d0dd425b-fdba-41b4-b9e6-f5161610bd7e"), 0, None)
        .err()
        .unwrap();
    assert!(code(&amb) == "account:account_ref_ambiguous");

    let hazel = edit_source(fx!("845b40b1-dc09-44fa-9910-22544c1424ba"), |r| {
        let txt = r["source"]["oracle_text"].as_str().unwrap();
        r["source"]["oracle_text"] = txt.split_once('\n').unwrap().1.into();
        for k in ["abilities", "lines"] {
            r["faces"][0]["result"][k].as_array_mut().unwrap().remove(0);
        }
    });
    let arc = accepted_manifest(CURRENT).unwrap();
    let (res, _) = block_account::account(&edited_card(arc, &hazel).unwrap()).unwrap();
    let refs: BTreeMap<_, _> = res
        .block_refs(0)
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            RefEntry::Ref(r) => Some((r.path.as_str(), r.r#ref.as_ref())),
            _ => None,
        })
        .collect();
    let tgt0 = ResolvedRef::Target(Box::new(ResolvedRefTarget { slot: 0 }));
    assert!(refs["/effects/0/steps/0/condition/what"] == &tgt0);
    assert!(refs["/effects/0/steps/0/instead/0/token/copyOf"] == &tgt0);

    let wurm = fx!("93cf50cf-0ecc-4d3e-abea-778c1ebacec4");
    let raw: Value = serde_json::from_str(wurm).unwrap();
    let mut effs = raw["faces"][0]["result"]["abilities"][1]["effects"]
        .as_array()
        .unwrap()
        .clone();
    effs[0]["condition"] = json!({"condition":"not","of":{"condition":"designation","who":{"player":"that-player"},"designation":"monarch"}});
    effs[0]["conditionPosition"] = "after".into();
    let (res, _) = accounted(wurm, 1, Some(effs)).unwrap();
    let ents: Vec<_> = res
        .block_refs(1)
        .unwrap()
        .iter()
        .map(|e| serde_json::to_value(e).unwrap())
        .collect();
    let ctrl = json!({"ref":"event-player","role":"controller-of-event-object"});
    for p in ["/effects/0/condition/of/who", "/effects/0/steps/0/who"] {
        assert!(ents.iter().find(|e| e["path"] == p).unwrap()["ref"] == ctrl);
    }

    assert!(
        reject_reason(fx!("553b9606-0519-4b85-b6ae-acc126e537e1"))
            == "static:conditional:is_filter"
    );
    let kite = changed(fx!("c2157f2c-a3a4-47aa-b33e-b2c65e11c2e5"), |r| {
        r["faces"][0]["result"]["abilities"][0]["effect"]["condition"]["what"] =
            json!({"ref":"enchanted","noun":"creature"});
    });
    assert!(reject_reason(&kite) == "static:attachment-kind");
}
