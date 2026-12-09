//! The ability's source and the permanent it is attached to, as mentions.
//! CR 113.7a, 301.5f, 303.4m, 400.7, 608.2h, 611.2c, 704.5m.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{CombatProhibitionScope, CombatRequirement, Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! frozen {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const ARMOR_OF_FAITH: &str = frozen!("1c482b20-b423-48ef-b162-53960d43b4f7");
const CROWN_OF_FLAMES: &str = frozen!("f14fb965-5ebc-427a-a5b8-149f54c64171");
const HEARTFIRE_IMMOLATOR: &str = frozen!("1e414a4f-6e76-4cbe-9c69-d52852cd5bc0");
const MANACLES_OF_DECAY: &str = frozen!("69095c25-6ae6-42f5-9c3d-1d8f86f03fae");
const KELDON_MANTLE: &str = frozen!("170cc0c4-0fba-4751-8613-e934b0438364");

fn lowered(name: &str, raw: &str) -> Box<mtg_contracts::Definition> {
    let result = mtg_witness::compile_pinned(raw);
    let CompileResult::Lowered { definition } = result else {
        panic!("{name} must lower: {result:?}");
    };
    assert_eq!(definition.name, name);
    definition.validate().unwrap();
    assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
    definition
}

fn game(extra: &[(&str, &str)], cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (name, raw) in extra {
        catalog.definitions.push(*lowered(name, raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "source-host-witness").step(TurnStep::PrecombatMain);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::new(board.libraries("Forest", 4).prepare())
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

fn enchant(g: &mut Game, aura: u32, host: ObjectId) {
    Driver::cast(g, CardId(aura));
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![host])).unwrap();
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, vec![]);
    assert_eq!(
        g.current(Driver::object(g, aura)).unwrap().attached_to,
        Some(AttachmentHost::Object(host))
    );
}

fn activate(g: &mut Game, card: u32, ability: u32, targets: Vec<TargetEntity>) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: Driver::object(g, card),
            ability: ActivatedAbilityIdentity::Printed { index: ability },
        },
    );
    mtg_witness::equipped::pay_to_priority(g, u64::MAX, targets);
}

fn resolve_all(g: &mut Game) {
    mtg_witness::equipped::pay_and_resolve(g, u64::MAX, vec![]);
}

fn pt(g: &Game, object: ObjectId) -> (Quantity, Quantity) {
    let c = g.characteristics(object).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

/// Crown of Flames returns to hand in response to its own pump: the pump
/// still reaches the creature it was attached to (CR 608.2h, 113.7a).
#[test]
fn a_departed_aura_pumps_its_last_known_host() {
    let mut g = game(
        &[("Crown of Flames", CROWN_OF_FLAMES)],
        &[
            ("Crown of Flames", 0, true),
            ("Grizzly Bears", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    enchant(&mut g, 0, bears);
    activate(&mut g, 0, 0, vec![]);
    activate(&mut g, 0, 1, vec![]);
    checked(&g);
    resolve_all(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Hand { owner: PlayerId(0) }
    );
    assert_eq!(pt(&g, bears), (Quantity::from(3), Quantity::from(2)));
    checked(&g);
}

/// Heartfire Immolator is sacrificed as a cost; its damage uses its last
/// known power (CR 113.7a, 608.2h).
#[test]
fn a_sacrificed_source_deals_damage_from_last_known_power() {
    let mut g = game(
        &[("Heartfire Immolator", HEARTFIRE_IMMOLATOR)],
        &[
            ("Heartfire Immolator", 0, false),
            ("Grizzly Bears", 1, false),
            ("Mountain", 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    activate(&mut g, 0, 0, vec![TargetEntity::Object { object: bears }]);
    checked(&g);
    resolve_all(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(
        g.current(Driver::object(&g, 1)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    checked(&g);
}

/// Manacles of Decay stops the creature it enchants from blocking this turn
/// (CR 611.2c).
#[test]
fn a_host_combat_restriction_applies_to_the_enchanted_creature() {
    let mut g = game(
        &[("Manacles of Decay", MANACLES_OF_DECAY)],
        &[
            ("Manacles of Decay", 0, true),
            ("Grizzly Bears", 1, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    enchant(&mut g, 0, bears);
    let ability = g.definition(CardId(0)).unwrap().activated.len() as u32 - 1;
    activate(&mut g, 0, ability, vec![]);
    resolve_all(&mut g);
    assert!(g.state.rules.effects.iter().any(|effect| matches!(
        &effect.kind,
        ResolvedEffectKind::CombatProhibition {
            affects: CombatProhibitionScope::Target { target },
            restriction: CombatRequirement::CantBlock,
        } if *target == bears
    )));
    checked(&g);
}

/// Keldon Mantle regenerates its host, which then survives Lightning Bolt
/// tapped (CR 701.19a).
#[test]
fn a_regenerated_host_survives_lethal_damage() {
    let mut g = game(
        &[("Keldon Mantle", KELDON_MANTLE)],
        &[
            ("Keldon Mantle", 0, true),
            ("Grizzly Bears", 0, false),
            ("Lightning Bolt", 0, true),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Swamp", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    enchant(&mut g, 0, bears);
    activate(&mut g, 0, 0, vec![]);
    resolve_all(&mut g);
    checked(&g);
    Driver::cast(&mut g, CardId(2));
    mtg_witness::equipped::pay_and_resolve(
        &mut g,
        u64::MAX,
        vec![TargetEntity::Object { object: bears }],
    );
    let host = g.current(bears).unwrap();
    assert_eq!(host.zone, Zone::Battlefield);
    assert!(host.tapped);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    checked(&g);
}

const NATURALIZE: &str = frozen!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");

const LIGHTNING_SPEAR: &str = frozen!("2202faf1-5638-46bf-8bf4-91870b669717");

fn sacrifice_ability(g: &Game, card: u32) -> u32 {
    let definition = g.definition(CardId(card)).unwrap();
    let found = definition.activated.iter().position(|ability| {
        ability
            .cost
            .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
    });
    found.unwrap() as u32
}

/// Two Lightning Spears; the second is activated. "Sacrifice this
/// Equipment" sacrifices that one, and "it" deals the damage (CR 700.7,
/// 608.2h). The first stays on the battlefield.
#[test]
fn this_equipment_sacrifices_the_activated_equipment() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[("Lightning Spear", LIGHTNING_SPEAR)],
            &[
                ("Lightning Spear", 0, false),
                ("Lightning Spear", 0, false),
                ("Grizzly Bears", 1, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
            ],
        );
        let bears = Driver::object(&g, 2);
        let ability = sacrifice_ability(&g, 1);
        let object = Driver::object(&g, 1);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index: ability },
            },
        );
        mtg_witness::equipped::pay_to_priority(
            &mut g,
            quantum,
            vec![TargetEntity::Object { object: bears }],
        );
        checked(&g);
        mtg_witness::equipped::pay_and_resolve(&mut g, quantum, vec![]);
        let zone = |g: &Game, card| g.current(Driver::object(g, card)).unwrap().zone;
        assert_eq!(zone(&g, 0), Zone::Battlefield);
        assert_eq!(zone(&g, 1), Zone::Graveyard { owner: PlayerId(0) });
        assert_eq!(zone(&g, 2), Zone::Graveyard { owner: PlayerId(1) });
        checked(&g);
    }
}

const MARK_OF_EVICTION: &str = frozen!("d9193641-a7f4-40d3-ac62-15015acece4e");
const CLOUDSHIFT: &str = frozen!("6879f5ce-7a1b-4606-bad1-885779b0d456");

/// Pass priority until P0's upkeep with a trigger on the stack, never
/// attacking or blocking.
fn to_own_upkeep_trigger(g: &mut Game) {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if d.reason == Reason::Priority
            && rules.turn.step == TurnStep::Upkeep
            && rules.active == Some(PlayerId(0))
            && !rules.stack.is_empty()
        {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            Reason::Blockers => d.block(vec![]),
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("P0's upkeep trigger never arrived");
}

fn cast_on(g: &mut Game, card: u32, target: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    let r = Driver::request(g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![target])).unwrap();
    Driver::pay(g, lands);
}

/// COR-16: Mark of Eviction, "At the beginning of your upkeep, return
/// enchanted creature and all Auras attached to that creature to their
/// owners' hands." Its trigger is on the stack over a Grizzly Bears that
/// also wears Armor of Faith (CR 608.2h, 113.7a, 400.7):
/// - destroyed in response, the Mark's last-known host and that host's
///   other Aura return;
/// - moved to a second Bears and then destroyed, its last host returns and
///   the first Bears keeps its Armor;
/// - the host flickered in response is a new object, which stays, and the
///   Auras that fell off it stay in the graveyard.
#[test]
fn cor16_mark_of_eviction_reads_its_last_known_host_and_its_auras() {
    let hand = Zone::Hand { owner: PlayerId(0) };
    let graveyard = Zone::Graveyard { owner: PlayerId(0) };
    for case in ["destroyed", "moved", "flickered"] {
        let mut g = game(
            &[
                ("Mark of Eviction", MARK_OF_EVICTION),
                ("Armor of Faith", ARMOR_OF_FAITH),
                ("Naturalize", NATURALIZE),
                ("Cloudshift", CLOUDSHIFT),
            ],
            &[
                ("Mark of Eviction", 0, true),
                ("Armor of Faith", 0, true),
                ("Grizzly Bears", 0, false),
                ("Grizzly Bears", 0, false),
                ("Naturalize", 0, true),
                ("Cloudshift", 0, true),
                ("Island", 0, false),
                ("Plains", 0, false),
                ("Forest", 0, false),
                ("Forest", 0, false),
                ("Plains", 0, false),
            ],
        );
        let (bears, other) = (Driver::object(&g, 2), Driver::object(&g, 3));
        cast_on(&mut g, 0, bears, &[6]);
        resolve_all(&mut g);
        cast_on(&mut g, 1, bears, &[7]);
        resolve_all(&mut g);
        let mark = Driver::object(&g, 0);
        for aura in [0, 1] {
            assert_eq!(
                g.current(Driver::object(&g, aura)).unwrap().attached_to,
                Some(AttachmentHost::Object(bears))
            );
        }
        to_own_upkeep_trigger(&mut g);
        assert_eq!(g.state.rules.stack.len(), 1, "the Mark's trigger");
        checked(&g);
        match case {
            "destroyed" => cast_on(&mut g, 4, mark, &[8, 9]),
            "moved" => {
                // No admitted card moves an Aura, so the attachment is
                // forged on a fork (CR 701.3a). A forged state is not
                // reachable from the scenario's inputs, so it is played on
                // without a snapshot restore.
                let mut forged = g.fork();
                forged
                    .state
                    .rules
                    .objects
                    .get_mut(&CardId(0))
                    .unwrap()
                    .attached_to = Some(AttachmentHost::Object(other));
                g = forged;
                cast_on(&mut g, 4, mark, &[8, 9]);
            }
            _ => cast_on(&mut g, 5, bears, &[10]),
        }
        resolve_all(&mut g);
        let at = |g: &Game, id: u32| g.state.rules.objects[&CardId(id)].zone;
        let expected = match case {
            "destroyed" => [graveyard, hand, hand, Zone::Battlefield],
            "moved" => [graveyard, Zone::Battlefield, Zone::Battlefield, hand],
            _ => [graveyard, graveyard, Zone::Battlefield, Zone::Battlefield],
        };
        assert_eq!(
            [0, 1, 2, 3].map(|id| at(&g, id)),
            expected,
            "{case}: Mark, Armor, enchanted Bears, other Bears"
        );
        if case == "moved" {
            assert_eq!(
                g.current(Driver::object(&g, 1)).unwrap().attached_to,
                Some(AttachmentHost::Object(bears))
            );
        }
        if case == "flickered" {
            assert_ne!(Driver::object(&g, 2), bears, "a new object (CR 400.7)");
        }
        if case != "moved" {
            assert_restorable(&g);
        }
    }
}
