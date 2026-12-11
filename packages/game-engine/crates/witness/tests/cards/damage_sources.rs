//! CR 120.1–2b, 608.2b/h: damage source object operands (target, pronoun, last-known destroyed artifact).
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record as r7, run_cases, setup};
use serde_json::{Value, json};

const RABID_BITE: &str = r7!("6d5dc34b-3eea-4b77-8db7-94bc30b14c4c");
const BACKLASH: &str = r7!("3db9bf7b-da4e-428f-aa5d-a0cd1afeb16c");
const GOBLIN_TINKERER: &str = r7!("0afc2d2f-4fdb-440f-9c35-45bf103c0437");
const VAULT_SKIRGE: &str = r7!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");
const WAVE_OF_RECKONING: &str = r7!("24f7143c-d43a-4120-baa0-0235b15d8186");
const ORNITHOPTER: &str = r7!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const RAKDOS_CHARM: &str = r7!("5e62b51d-faec-4aa0-9504-cf2c282d08ea");

fn steps(raw: &str, path: &[&str]) -> (Value, Vec<Value>) {
    let mut v = serde_json::to_value(mtg_witness::lower(raw)).unwrap();
    for k in path {
        v = match k.parse::<usize>() {
            Ok(i) if v.is_array() => v[i].take(),
            _ => v[*k].take(),
        };
    }
    let s = v["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["node"]["do"].clone())
        .collect();
    (v, s)
}

#[test]
fn damage_source_operands_and_goblin_tinkerer_last_known_or_gone_target() {
    let (t0, pow0) = (
        json!({"ref": "target", "slot": 0}),
        json!({"amount": "stat_of", "object": {"ref": "target", "slot": 0}, "stat": "power"}),
    );
    let (spell, rabid) = steps(RABID_BITE, &["spell"]);
    let [dmg] = rabid.as_slice() else {
        panic!("1 step")
    };
    let slots = spell["targets"].as_array().unwrap();
    assert!(
        dmg["verb"] == "damage"
            && dmg["source"] == t0
            && dmg["hits"][0]["to"] == json!([{"to": "ref", "who": {"ref": "target", "slot": 1}}])
            && dmg["hits"][0]["amount"] == pow0
            && slots.len() == 2
            && slots[0]["filter"] != slots[1]["filter"]
    );

    let (_, backlash) = steps(BACKLASH, &["spell"]);
    let [tap, dmg] = backlash.as_slice() else {
        panic!("2 steps")
    };
    assert!(
        tap["verb"] == "tap"
            && dmg["source"] == t0
            && dmg["hits"][0]["amount"] == pow0
            && dmg["hits"][0]["to"]
                == json!([{"to": "players", "players": {"player": "controller_of", "object": t0}}])
    );

    let (_, tink) = steps(GOBLIN_TINKERER, &["activated", "0", "program"]);
    let [dest, dmg] = tink.as_slice() else {
        panic!("2 steps")
    };
    assert!(
        dest["verb"] == "destroy"
            && dmg["source"] == t0
            && dmg["hits"][0]["to"][0]["who"] == json!({"ref": "source"})
            && dmg["hits"][0]["amount"]
                == json!({"amount": "stat_of", "object": t0, "stat": "mana_value"})
    );

    for q in [1, u64::MAX] {
        // Destroyed Sol Ring deals its last-known mana value (1) to Goblin Tinkerer.
        let mut g = setup(
            &[GOBLIN_TINKERER],
            "any; profile=damage-sources; seed=5; empty; 0B Goblin Tinkerer; 1B Sol Ring; 0B Mountain",
        );
        let (tink, ring) = (g.obj(0), g.obj(1));
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: tink,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        g.finish_pay()
            .quantum(q)
            .targets(vec![TargetEntity::Object { object: ring }])
            .to_priority();
        while !g.state.rules.stack.is_empty() {
            assert_eq!(Driver::request(&mut g, q).reason, Reason::Priority);
            exec(&mut g, "pass");
        }
        assert!(g.zone(ring).is_none());
        check(&g, "dmg 0=1");
        g.validate_state().unwrap();
        exec(&mut g, "recover");

        // Vault Skirge bounced in response -> illegal target, 0 damage, no lifelink gain.
        let mut g = setup(
            &[GOBLIN_TINKERER, VAULT_SKIRGE],
            "any; profile=damage-sources; seed=5; empty; 0B Goblin Tinkerer; 1B Vault Skirge; 0B Mountain; 0H Unsummon; 0B Island",
        );
        let (tink, skirge) = (g.obj(0), g.obj(1));
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: tink,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        g.finish_pay()
            .quantum(q)
            .targets(vec![TargetEntity::Object { object: skirge }])
            .to_priority();
        exec(&mut g, "play 3 t=1 pay=4 prio");
        while !g.state.rules.stack.is_empty() {
            assert_eq!(Driver::request(&mut g, q).reason, Reason::Priority);
            exec(&mut g, "pass");
        }
        assert!(g.zone(skirge).is_none());
        check(&g, "dmg 0=0; life 1=40");
        g.validate_state().unwrap();
        exec(&mut g, "recover");
    }
}

#[test]
fn each_creature_deals_its_own_damage_in_one_event() {
    run_cases(&[
        (
            // CR 120.3, 608.2h: each member is a source with its own power,
            // deathtouch and lifelink; a 0-power member deals nothing.
            "wave of reckoning",
            &[WAVE_OF_RECKONING, ORNITHOPTER],
            "any; 0H Wave of Reckoning; 0B Plains*5; 0B Vampire Nighthawk; 1B Grizzly Bears; \
             1B Ornithopter; life 0=20; libs Plains*4",
            "cast 0; pay 1,2,3,4,5; settle",
            "zone 6=G0; zone 7=G1; zone 8=B; life 0=22",
        ),
        (
            // CR 608.2h: each member's recipient is its own controller.
            "rakdos charm",
            &[RAKDOS_CHARM],
            "any; 0H Rakdos Charm; 0B Swamp; 0B Mountain; 0B Grizzly Bears*2; \
             1B Vampire Nighthawk; life 0=20; life 1=20; libs Plains*4",
            "cast 0; mode 2; pay 1,2; settle",
            "life 0=18; life 1=20",
        ),
    ]);
}
