use super::tests::{EditedSource, Fixture, card_fixture as fx, changed, composed};
use super::*;
use crate::tests::CURRENT;
use kir::Node;
use serde_json::json;

fn first_line(raw: &str) -> EditedSource {
    changed(raw, |r| {
        let first = r["source"]["oracle_text"]
            .as_str()
            .unwrap()
            .split('\n')
            .next()
            .unwrap()
            .to_owned();
        let res = &mut r["faces"][0]["result"];
        for k in ["lines", "abilities"] {
            res[k].as_array_mut().unwrap().truncate(1);
        }
        (res["lines"][0]["text"], r["source"]["oracle_text"]) = (json!(first), json!(first));
    })
}

fn code_at<'a>(fixture: impl Into<Fixture<'a>>, index: usize) -> Option<String> {
    let f = super::tests::blockers(accepted_manifest(CURRENT).unwrap(), fixture);
    let hit = f.blocks.iter().find(|(b, _)| *b == index).map(|(_, f)| f);
    hit.or(f.bindings.first())
        .or(f.card.as_ref())
        .map(|f| crate::coverage::reason_code(&f.path, &f.reason, None))
}

fn reads_exiled(nodes: &[Node], atoms: &str) {
    let [_, Node::If { condition, .. }] = nodes else {
        panic!("{nodes:?}")
    };
    let s = format!("{condition:?}");
    for n in [
        "Result { step: 0",
        "destination: Some(Exile)",
        "AtLeast",
        "Quantity(1)",
    ]
    .into_iter()
    .chain(atoms.split('|'))
    {
        assert!(s.contains(n), "missing `{n}` in {s}");
    }
}

fn seq(p: &SpellProgram) -> &[Node] {
    let [
        Instruction::Kernel {
            node: Node::Seq(n), ..
        },
    ] = p.instructions.as_slice()
    else {
        panic!()
    };
    n
}

#[test]
fn exiled_card_reads_decisions_and_joined_sequences() {
    let portal = fx!("8430ae03-2d4c-4031-aa29-4d53815ded78");
    let nibblers = fx!("458800d3-47b7-4f28-8371-25c8d1e60011");
    let p_def = composed(&first_line(portal));
    let nodes = seq(&p_def.activated[0].program);
    assert!(
        format!("{:?}", nodes[0]).contains("Move") && format!("{:?}", nodes[0]).contains("Exile")
    );
    reads_exiled(nodes, "Type { kind: Creature }");

    let non_cr = changed(&first_line(portal), |r| {
        r["faces"][0]["result"]["abilities"][0]["effects"][1]["condition"]["filter"] =
            json!({"nonTypes":["creature"],"cls":"card"});
    });
    probe::with(|p| p.skip_printed_lines = true);
    let neg_def = composed(&non_cr);
    reads_exiled(
        seq(&neg_def.activated[0].program),
        "NotType { kind: Creature }",
    );
    probe::with(|p| p.skip_printed_lines = false);

    assert!((code_at(nibblers, 0), code_at(nibblers, 1)) == (None, None));
    let n_def = composed(&first_line(nibblers));
    let nn = seq(&n_def.activated[0].program);
    assert!(matches!(
        &nn[0],
        Node::Do(Verb::ExileLibraryTop { until: None, .. })
    ));
    reads_exiled(nn, "Type { kind: Land }");

    let tidal = fx!("1c45e872-3af8-47a4-9dc7-a99c293338f8");
    let does = kir::Cond::Decision {
        step: 0,
        is: kir::StepDecision::Accepted,
    };
    let t_def = composed(tidal);
    assert!(
        matches!(seq(&t_def.triggered[0].program), [Node::Optional { .. }, Node::If { condition, otherwise: None, .. }] if *condition == does)
    );
    let dont = changed(tidal, |r| {
        r["faces"][0]["result"]["abilities"][0]["effects"][1]["condition"]["condition"] =
            json!("you-dont");
        let rep = |v: &mut serde_json::Value| {
            *v = json!(v.as_str().unwrap().replace("If you do,", "If you don't,"))
        };
        rep(&mut r["source"]["oracle_text"]);
        for l in r["faces"][0]["result"]["lines"].as_array_mut().unwrap() {
            rep(&mut l["text"]);
        }
    });
    let d_def = composed(&dont);
    assert!(
        matches!(&seq(&d_def.triggered[0].program)[1], Node::If { condition: kir::Cond::Not { condition }, .. } if **condition == does)
    );
    let mand = changed(tidal, |r| {
        r["faces"][0]["result"]["abilities"][0]["effects"][0]["steps"][0]
            .as_object_mut()
            .unwrap()
            .remove("optional");
    });
    assert!(code_at(&mand, 0).as_deref() == Some("account:account_decision_unlinked"));

    for (raw, idx, atoms, until) in [
        (
            fx!("1e080c7d-102c-4d28-bcb9-62b36d400d13"),
            1,
            "Type { kind: Creature }|Goblin",
            "EndOfControllerNextTurn",
        ),
        (
            fx!("5e7eca9c-a7b8-4b7b-a0a0-e8937530145a"),
            0,
            "NotType { kind: Land }",
            "EndOfTurn",
        ),
    ] {
        assert!(code_at(raw, idx).is_none());
        let def = composed(raw);
        let trig = def.triggered.iter().find(|t| matches!(t.program.instructions.as_slice(), [Instruction::Kernel { source_block, .. }] if *source_block as usize == idx)).unwrap();
        let ns = seq(&trig.program);
        let s = format!("{ns:?}");
        assert!(
            s.contains("ExileLibraryTop")
                && s.contains("GrantPlay")
                && s.contains("LiveResult")
                && s.contains(until)
        );
        reads_exiled(ns, atoms);
    }
}
