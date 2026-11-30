//! The damage source is an object operand (CR 120.1, 608.2b, 608.2h): the
//! source itself, an announced target, or the permanent a pronoun names.
//! Each witness pins the lowered source from frozen R7-2 source. Rabid Bite
//! also resolves: its two object targets announce independently with their
//! own filters (CR 115.3, 601.2c), the source deals damage equal to its
//! power as the spell resolves, and a source that left before resolution
//! is an illegal target and deals none (CR 608.2b). Each run replays in all
//! trace modes at quanta 1 and u64::MAX. The same slot evidence binds a
//! mode's anaphor to its own mode's occurrence (Moment of Valor, HONK!).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;
use serde_json::{Value, json};

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r7/",
            "27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

/// "Target creature you control deals damage equal to its power to target
/// creature you don't control."
const RABID_BITE: &str = r7!("6d5dc34b-3eea-4b77-8db7-94bc30b14c4c");
/// "Tap target untapped creature. That creature deals damage equal to its
/// power to its controller."
const BACKLASH: &str = r7!("3db9bf7b-da4e-428f-aa5d-a0cd1afeb16c");
/// "When Dong Zhou enters, target creature an opponent controls deals damage
/// equal to its power to that player."
const DONG_ZHOU: &str = r7!("a1da64bc-8cff-4c89-9b9c-db0ddff5abc4");
/// "Until end of turn, target creature you control gets +1/+1 and target
/// creature an opponent controls gets -1/-1."
const SKULDUGGERY: &str = r7!("9100530e-2bd0-487e-a4eb-13dabd55b678");
/// "Up to two target creatures you control each deal damage equal to their
/// power to target creature an opponent controls."
const ALLIES_AT_LAST: &str = r7!("c15e5e93-2eff-407d-ae75-437e36ef85ba");
/// "{R}, {T}: Destroy target artifact. That artifact deals damage equal to
/// its mana value to this creature."
const GOBLIN_TINKERER: &str = r7!("0afc2d2f-4fdb-440f-9c35-45bf103c0437");
/// "Target creature you control deals damage equal to its power to any
/// target."
const SOULS_FIRE: &str = r7!("62d7ed6e-c386-477e-b155-982c3790f842");
/// "Choose one — • Untap target creature. It gets +1/+0 and gains
/// indestructible until end of turn. • Destroy target creature with power 4
/// or greater."
const MOMENT_OF_VALOR: &str = r7!("bfac8072-2bbc-43ca-b141-9cd0799840f7");
/// "Choose one — • The Goose is Loose — Destroy target artifact or
/// enchantment. Its controller creates a Food token. • The Goose Laid an Egg
/// — Put a +1/+1 counter on target creature. You create a Food token."
const HONK: &str = r7!("f1eb4732-2d96-4398-bc0e-0560b4e3ea3a");

fn lowered(raw: &str) -> mtg_contracts::Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("damage source witness failed to lower: {result:?}");
    };
    *definition
}

fn program(raw: &str, path: &[&str]) -> Value {
    let mut value = serde_json::to_value(lowered(raw)).unwrap();
    for key in path {
        value = match key.parse::<usize>() {
            Ok(index) if value.is_array() => value[index].take(),
            _ => value[*key].take(),
        };
    }
    value
}

fn steps(program: &Value) -> Vec<Value> {
    program["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["node"]["do"].clone())
        .collect()
}

fn target(slot: u32) -> Value {
    json!({"ref": "target", "slot": slot})
}

fn power_of(slot: u32) -> Value {
    json!({"amount": "stat_of", "object": target(slot), "stat": "power"})
}

#[track_caller]
fn declines(raw: &str, reason: &str) {
    let result = mtg_witness::compile_pinned(raw);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { reason: actual, .. }
            if actual == reason),
        "expected rejection {reason}, got {result:?}"
    );
}

/// An announced target deals the damage, and "its power" reads it.
#[test]
fn a_target_creature_deals_damage_equal_to_its_power() {
    let spell = program(RABID_BITE, &["spell"]);
    let [damage] = steps(&spell).try_into().unwrap();
    assert_eq!(damage["verb"], "damage");
    assert_eq!(damage["source"], target(0));
    assert_eq!(damage["to"], json!({"to": "ref", "who": target(1)}));
    assert_eq!(damage["amount"], power_of(0));
    let slots = spell["targets"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_ne!(slots[0]["filter"], slots[1]["filter"]);
}

/// A pronoun source names the permanent an earlier instruction acted on;
/// "its controller" is that permanent's controller.
#[test]
fn a_pronoun_source_names_the_tapped_target() {
    let [tap, damage] = steps(&program(BACKLASH, &["spell"])).try_into().unwrap();
    assert_eq!(tap["verb"], "tap");
    assert_eq!(damage["source"], target(0));
    assert_eq!(damage["amount"], power_of(0));
    assert_eq!(
        damage["to"],
        json!({"to": "players", "players": {"player": "controller_of", "object": target(0)}})
    );
}

/// A triggered ability's target deals the damage too.
#[test]
fn a_triggered_target_deals_the_damage() {
    let [damage] = steps(&program(DONG_ZHOU, &["triggered", "0", "program"]))
        .try_into()
        .unwrap();
    assert_eq!(damage["source"], target(0));
    assert_eq!(damage["amount"], power_of(0));
}

/// CR 115.3, 601.2c: object occurrences with different filters announce
/// independently outside a fight, a mode or a simultaneous verb.
#[test]
fn differently_filtered_object_targets_announce_independently() {
    let spell = program(SKULDUGGERY, &["spell"]);
    let slots = spell["targets"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_ne!(slots[0]["filter"], slots[1]["filter"]);
}

/// CR 608.2c, 700.2: every mode announces its own slot 0, and a mode's
/// anaphor names its own mode's occurrence: "It" is the creature this mode
/// untapped, and "its controller" the controller of this mode's artifact,
/// never the other mode's differently filtered target.
#[test]
fn a_modes_anaphor_names_its_own_modes_target() {
    let [untap, pump, indestructible] = steps(&program(
        MOMENT_OF_VALOR,
        &["modal_spell", "selections", "1"],
    ))
    .try_into()
    .unwrap();
    let one = json!({"object": target(0), "set": "one"});
    assert_eq!(untap["verb"], "untap");
    assert_eq!(untap["what"], one);
    assert_eq!(pump["what"], one);
    assert_eq!(indestructible["what"], one);
    let [first, second] = ["1", "2"].map(|mode| {
        let slots =
            program(MOMENT_OF_VALOR, &["modal_spell", "selections", mode])["targets"].clone();
        assert_eq!(slots.as_array().unwrap().len(), 1);
        slots[0].clone()
    });
    assert_ne!(first["filter"], second["filter"]);
    assert_ne!(first["selection_id"], second["selection_id"]);

    let [destroy, food] = steps(&program(HONK, &["modal_spell", "selections", "1"]))
        .try_into()
        .unwrap();
    assert_eq!(destroy["what"], one);
    assert_eq!(
        food["controller"],
        json!({"player": "controller_of", "object": target(0)})
    );
    let [_, egg_food] = steps(&program(HONK, &["modal_spell", "selections", "2"]))
        .try_into()
        .unwrap();
    assert_eq!(egg_food["controller"]["player"], "is");
}

/// Several sources, a source an earlier instruction moved (CR 400.7), and
/// object and player occurrences on separate announcement routes stay
/// rejected.
#[test]
fn unproved_damage_sources_reject() {
    declines(ALLIES_AT_LAST, "operand:target:up_to");
    declines(GOBLIN_TINKERER, "operand:object:pronoun:moved_target");
    declines(
        SOULS_FIRE,
        "empty selection or mixed creature/player target domains",
    );
}

/// CR 608.2b: Rabid Bite's source deals its power; an Unsummon in response
/// leaves the source illegal and the recipient undamaged.
#[test]
fn rabid_bite_resolves_with_its_source_target() {
    for (respond, quantum) in [(false, 1), (false, u64::MAX), (true, 1), (true, u64::MAX)] {
        let mut catalog = FixtureCatalog::Witness.get().clone();
        catalog.definitions.push(lowered(RABID_BITE));
        catalog
            .definitions
            .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let mut g = Game::new(
            Board::new(catalog, "damage-sources")
                .step(TurnStep::PrecombatMain)
                .seats(2)
                .seed([5; 32])
                .permanent_or_hand("Rabid Bite", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Colossal Dreadmaw", 1, 1, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Unsummon", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .prepare(),
        );
        let (bears, dreadmaw) = (Driver::object(&g, 1), Driver::object(&g, 2));
        Driver::cast(&mut g, CardId(0));
        // One announcement picks both slots; each slot offers only the
        // creature its own filter admits.
        let d = Driver::request(&mut g, quantum);
        let [source, recipient] = [bears, dreadmaw].map(|object| {
            d.index(&Candidate::Object { object })
                .expect("offered target")
        });
        Driver::answer(
            &mut g,
            quantum,
            Answer::Pick {
                picks: vec![vec![source], vec![recipient]],
            },
        );
        Driver::pay(&mut g, &[3, 4]);
        if respond {
            Driver::cast(&mut g, CardId(5));
            Driver::pick_object(&mut g, bears);
            Driver::pay(&mut g, &[6]);
        }
        for _ in 0..24 {
            let d = Driver::request(&mut g, quantum);
            assert_eq!(d.reason, Reason::Priority, "{d:?}");
            if g.state.rules.stack.is_empty() {
                break;
            }
            Driver::pass(&mut g);
        }
        assert!(g.state.rules.stack.is_empty());
        let damage = g.current(dreadmaw).unwrap().marked_damage.clone();
        if respond {
            assert_eq!(g.zone(bears), None);
            assert_eq!(damage, Quantity::zero());
        } else {
            assert_eq!(g.zone(bears), Some(Zone::Battlefield));
            assert_eq!(damage, Quantity::from(2));
        }
        g.validate_state().unwrap();
        assert_recoverable((&g).into());
    }
}
