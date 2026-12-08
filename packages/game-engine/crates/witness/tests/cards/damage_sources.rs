//! The damage source is an object operand (CR 120.1, 608.2b, 608.2h): the
//! source itself, an announced target, or the permanent a pronoun names.
//! Each witness pins the lowered source from pinned Oracle text. Rabid Bite
//! also resolves: its two object targets announce independently with their
//! own filters (CR 115.3, 601.2c), the source deals damage equal to its
//! power as the spell resolves, and a source that left before resolution
//! is an illegal target and deals none (CR 608.2b). Each run replays in all
//! trace modes at quanta 1 and u64::MAX. The same slot evidence binds a
//! mode's anaphor to its own mode's occurrence (Moment of Valor, HONK!).
//! Goblin Tinkerer's destroyed target deals damage as it last existed
//! (CR 608.2h, last sentence), with its last controller's lifelink; a
//! clause-only kernel reads a returned creature's last-known power.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;
use serde_json::{Value, json};

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Target creature you control deals damage equal to its power to target
/// creature you don't control."
const RABID_BITE: &str = r7!("6d5dc34b-3eea-4b77-8db7-94bc30b14c4c");
/// "Tap target untapped creature. That creature deals damage equal to its
/// power to its controller."
const BACKLASH: &str = r7!("3db9bf7b-da4e-428f-aa5d-a0cd1afeb16c");
/// "{R}, {T}: Destroy target artifact. That artifact deals damage equal to
/// its mana value to this creature."
const GOBLIN_TINKERER: &str = r7!("0afc2d2f-4fdb-440f-9c35-45bf103c0437");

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

/// An announced target deals the damage, and "its power" reads it.
#[test]
fn a_target_creature_deals_damage_equal_to_its_power() {
    let spell = program(RABID_BITE, &["spell"]);
    let [damage] = steps(&spell).try_into().unwrap();
    assert_eq!(damage["verb"], "damage");
    assert_eq!(damage["source"], target(0));
    assert_eq!(
        damage["hits"][0]["to"],
        json!([{"to": "ref", "who": target(1)}])
    );
    assert_eq!(damage["hits"][0]["amount"], power_of(0));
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
    assert_eq!(damage["hits"][0]["amount"], power_of(0));
    assert_eq!(
        damage["hits"][0]["to"],
        json!([{"to": "players", "players": {"player": "controller_of", "object": target(0)}}])
    );
}

/// "Vault Skirge": an artifact creature with lifelink (CR 702.15b), mana
/// value 2.
const VAULT_SKIRGE: &str = r7!("64cf5d59-7bcd-4b0b-a160-c8468d4c0f60");

fn tinkerer_game(
    definitions: Vec<mtg_contracts::Definition>,
    cards: &[(&str, u8, u8, bool)],
) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(definitions);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "damage-sources")
        .step(TurnStep::PrecombatMain)
        .seed([5; 32]);
    for &(name, owner, controller, hand) in cards {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    Game::new(board.empty_libraries().prepare())
}

/// Activate card 0's first ability on `target`, paying from P0's lands.
fn activate_on(g: &mut Game, quantum: u64, target: ObjectId) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: Driver::object(g, 0),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    mtg_witness::equipped::pay_to_priority(
        g,
        quantum,
        vec![TargetEntity::Object { object: target }],
    );
}

fn resolve_stack(g: &mut Game, quantum: u64) {
    for _ in 0..24 {
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(g);
    }
    panic!("stack did not resolve");
}

fn life(g: &Game, player: u8) -> Quantity {
    g.state.rules.players[player as usize].life.clone()
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    assert_recoverable(g.into());
}

/// CR 608.2h (last sentence), 120.2b: Goblin Tinkerer's "Destroy target
/// artifact. That artifact deals damage equal to its mana value to this
/// creature" has the destroyed artifact deal the damage as it last existed.
/// The source is the target, never the ability's source.
#[test]
fn a_destroyed_target_deals_damage_as_it_last_existed() {
    let [destroy, damage] = steps(&program(GOBLIN_TINKERER, &["activated", "0", "program"]))
        .try_into()
        .unwrap();
    assert_eq!(destroy["verb"], "destroy");
    assert_eq!(damage["source"], target(0));
    assert_eq!(damage["hits"][0]["to"][0]["who"], json!({"ref": "source"}));
    assert_eq!(
        damage["hits"][0]["amount"],
        json!({"amount": "stat_of", "object": target(0), "stat": "mana_value"})
    );
    for quantum in [1, u64::MAX] {
        let mut g = tinkerer_game(
            vec![lowered(GOBLIN_TINKERER)],
            &[
                ("Goblin Tinkerer", 0, 0, false),
                ("Sol Ring", 1, 1, false),
                ("Mountain", 0, 0, false),
            ],
        );
        let (tinkerer, ring) = (Driver::object(&g, 0), Driver::object(&g, 1));
        activate_on(&mut g, quantum, ring);
        resolve_stack(&mut g, quantum);
        assert_eq!(g.zone(ring), None);
        assert_eq!(
            g.current(tinkerer).unwrap().marked_damage,
            Quantity::from(1)
        );
        checked(&g);
    }
}

/// CR 608.2b: a target that left before resolution is illegal, so nothing
/// is destroyed and it deals no damage.
#[test]
fn a_target_gone_before_resolution_deals_no_damage() {
    for quantum in [1, u64::MAX] {
        let mut g = tinkerer_game(
            vec![lowered(GOBLIN_TINKERER), lowered(VAULT_SKIRGE)],
            &[
                ("Goblin Tinkerer", 0, 0, false),
                ("Vault Skirge", 1, 1, false),
                ("Mountain", 0, 0, false),
                ("Unsummon", 0, 0, true),
                ("Island", 0, 0, false),
            ],
        );
        let (tinkerer, skirge) = (Driver::object(&g, 0), Driver::object(&g, 1));
        let before1 = life(&g, 1);
        activate_on(&mut g, quantum, skirge);
        Driver::cast(&mut g, CardId(3));
        Driver::pick_object(&mut g, skirge);
        Driver::pay(&mut g, &[4]);
        resolve_stack(&mut g, quantum);
        assert_eq!(g.zone(skirge), None);
        assert_eq!(g.current(tinkerer).unwrap().marked_damage, Quantity::zero());
        assert_eq!(life(&g, 1), before1);
        checked(&g);
    }
}
