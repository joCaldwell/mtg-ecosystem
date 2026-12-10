//! Source-keyed grouped damage triggers: summed damage to dealer's current/LKI controller (Visions
//! of Brutality with steal & blink), disagreeing-appearance forgery rejection, and Guilty Conscience.
//! CR 120.9, 400.7, 510.2, 603.2c, 608.2h.
use super::*;
use mtg_witness::{check, exec, record, setup};

const VISIONS: &str = record!("66553485-4e9d-4049-9e80-3ac903f8127a");
const GUILTY: &str = record!("a1439ace-5880-4fb8-a321-ec8063e7ed0e");
const DEMON: &str = record!("2572add6-c0b1-44bd-8713-1e94e3fe69d6");
const ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const BLINK: &str = record!("a3ec6b5d-08ec-4ae0-b1db-c4b87a1849c7");

fn group(entry: &StackInstance) -> Vec<(ObjectId, Quantity)> {
    let StackKind::Triggered {
        witness:
            TriggerEventWitness::Grouped {
                player: None,
                members,
            },
        ..
    } = &entry.kind
    else {
        panic!("expected source-keyed group");
    };
    members
        .iter()
        .map(|m| match &m.witness {
            TriggerEventWitness::DamageDealt { damage, .. } => {
                (damage.source.object, damage.amount.clone())
            }
            other => panic!("expected damage member: {other:?}"),
        })
        .collect()
}

#[test]
fn grouped_damage_source_visions_and_guilty_conscience() {
    // Visions of Brutality: Demon deals 1 to itself + 4 seats -> one 5-member group; Blind with Anger
    // steals Demon to P1 (+ optional Momentary Blink returning Demon to P0): P1 loses 5 (current or LKI).
    for blink in [false, true] {
        let mut g = setup(
            &[VISIONS, DEMON, ANGER, BLINK],
            "any; 0B Pestilence Demon; 0H Visions of Brutality; 0B Swamp*3; \
             1H Blind with Anger; 1B Mountain*4; 1H Momentary Blink; 1B Plains*2; libs Island*6",
        );
        let demon = g.obj(0);
        exec(&mut g, "play 1 t=0 pay=2,3 check");
        let aura = g.obj(1);
        check(&g, "attach 1=0");
        exec(&mut g, "use 0 pay=4 prio");
        drive(&mut g, &[], triggered);
        let [entry] = g.state.rules.stack.as_slice() else {
            panic!("one summed group")
        };
        assert_eq!(
            (entry.source, group(entry)),
            (Some(aura), vec![(demon, 1.into()); 5])
        );
        check(&g, "life 0=39; life 1=39; life 2=39; life 3=39");

        // Disagreeing member match_source appearance fails trigger validation.
        let mut forged = g.fork();
        let mut st = serde_json::to_value(&g.state).unwrap();
        let p = &mut st["stack"][0]["kind"]["witness"]["members"][1]["witness"]["match_source"]["characteristics"]
            ["power"];
        assert_eq!(p.as_str(), Some("7"));
        *p = "9".into();
        forged.state = serde_json::from_value(st).unwrap();
        assert!(
            forged
                .validate_trigger_state()
                .unwrap_err()
                .contains("inconsistent grouped damage source facts")
        );

        exec(&mut g, "recover; pass; play 5 t=0 pay=6,7,8,9 prio");
        let spell = g.top().unwrap().id;
        drive(&mut g, &[], |g| {
            g.state.rules.stack.iter().all(|e| e.id != spell)
        });
        check(&g, "ctrl 0=1");
        if blink {
            exec(&mut g, "pass; play 10 t=0 pay=11,12 prio");
            let sp = g.top().unwrap().id;
            drive(&mut g, &[], |g| {
                g.state.rules.stack.iter().all(|e| e.id != sp)
            });
            assert_ne!(g.obj(0), demon);
            assert!(g.current(aura).is_err());
            check(&g, "zone 0=B; ctrl 0=0");
        }
        check(&g, "stack=1");
        exec(&mut g, "recover");
        g = restore_snapshot(&g, &g.snapshot().unwrap());
        exec(&mut g, "settle");
        check(&g, "life 0=39; life 1=34; life 2=39; life 3=39");
    }

    // Guilty Conscience: summed 5 damage dealt back to Demon (1+5=6... triggers again for 5 -> kills 7/6 Demon).
    let mut g = setup(
        &[GUILTY, DEMON],
        "any; 0B Pestilence Demon; 0H Guilty Conscience; 0B Plains; 0B Swamp; libs Island*6",
    );
    let demon = g.obj(0);
    exec(&mut g, "play 1 t=0 pay=2 check");
    let aura = g.obj(1);
    exec(&mut g, "use 0 pay=3 prio");
    drive(&mut g, &[], triggered);
    let [entry] = g.state.rules.stack.as_slice() else {
        panic!("one Guilty Conscience trigger")
    };
    assert_eq!(
        (entry.source, group(entry)),
        (Some(aura), vec![(demon, 1.into()); 5])
    );
    exec(&mut g, "recover; settle");
    check(&g, "zone 0=G0; life 0=39; life 1=39; life 2=39; life 3=39");
}
