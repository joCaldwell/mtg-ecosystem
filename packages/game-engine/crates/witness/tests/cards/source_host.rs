//! The ability's source and the permanent it is attached to, as mentions.
//! CR 113.7a, 301.5f, 303.4m, 400.7, 608.2h, 611.2c, 704.5m.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_contracts::kir::{CombatProhibitionScope, CombatRequirement, Ref, Tiers, definition_tiers};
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
const SUN_CLASP: &str = frozen!("cb8f5ee4-285a-4c37-adcb-514b3e4bdad3");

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

fn mentions(definition: &mtg_contracts::Definition, reference: Ref) -> bool {
    let needle = format!("{reference:?}");
    super::has_verb(definition, |verb| format!("{verb:?}").contains(&needle))
}

#[track_caller]
fn rejected(raw: &str, path: &str, reason: &str) {
    let result = mtg_witness::compile_pinned(raw);
    assert!(
        matches!(&result, CompileResult::Unsupported { path: p, reason: r } if p == path && r == reason),
        "expected {path} rejection {reason}, got {result:?}"
    );
}

#[test]
fn the_attached_host_lowers_across_verbs_on_unrelated_cards() {
    for (name, raw) in [
        ("Armor of Faith", ARMOR_OF_FAITH),
        ("Crown of Flames", CROWN_OF_FLAMES),
        ("Manacles of Decay", MANACLES_OF_DECAY),
        (
            "Freed from the Real",
            frozen!("03d32ace-dd99-48c6-bcae-9b915d041aef"),
        ),
        (
            "Colossification",
            frozen!("05c5ee65-651b-4bfb-b57f-305026507135"),
        ),
        ("Keldon Mantle", KELDON_MANTLE),
        (
            "Quiet Disrepair",
            frozen!("311666bf-705b-4f78-a0b3-0d5bf46db205"),
        ),
        ("Cooped Up", frozen!("3e8bcb44-b875-4fe4-b96f-97a20cbfec93")),
        ("Sun Clasp", SUN_CLASP),
        (
            "Fatal Attraction",
            frozen!("e5d896f0-78ed-4374-bca0-9b1a70cab86c"),
        ),
    ] {
        assert!(
            mentions(&lowered(name, raw), Ref::AttachedTo),
            "{name} acts on its host"
        );
    }
}

#[test]
fn the_source_lowers_as_a_mention_on_unrelated_cards() {
    for (name, raw) in [
        ("Heartfire Immolator", HEARTFIRE_IMMOLATOR),
        (
            "Phyrexian War Beast",
            frozen!("0c93c418-e10b-4a6d-bddb-3b786bb6a928"),
        ),
        (
            "Omnath, Locus of Rage",
            frozen!("1816eede-c5bd-49df-958f-a3af64cb2932"),
        ),
    ] {
        assert!(
            mentions(&lowered(name, raw), Ref::Source),
            "{name} names its source"
        );
    }
}

/// Shapes the account or a lowerer declines stay whole-card rejections.
#[test]
fn unsupported_source_and_host_neighbours_reject_where_located() {
    // "When this artifact is put into a graveyard from the battlefield, if
    // it was a creature, return this card": the card it became is moved;
    // the card stops at its intervening condition.
    rejected(
        frozen!("5d19c68d-6eb8-4b34-9f31-c26931e59670"),
        "abilities.condition",
        "unsupported complete intervening-if condition",
    );
    // "Return enchanted creature and this Aura": the host after the source
    // itself has moved in the same instruction.
    rejected(
        frozen!("039e2e39-8f7f-43f2-8448-de35ef7b8dc1"),
        "account",
        "account:attached:source-moved",
    );
    // "As long as enchanted permanent is a creature": the counters on the
    // enchanted permanent lower (CR 122.1); the conditional static stops.
    rejected(
        frozen!("6629e5f3-ac59-48f8-b09c-3b98f59b9922"),
        "static",
        "static:conditional:is_filter",
    );
    // "Put an aim counter on Hankyu" inside an ability granted to the
    // equipped creature: the card's name is the grantor (CR 201.5a), which
    // takes no counters there.
    rejected(
        frozen!("940909b2-f59e-4f87-a119-675efd60a5bc"),
        "operand",
        "operand:object:quoted:self",
    );
    // A dies trigger counting the source's counters gets past the source
    // and stops at the token's parameterized keyword.
    rejected(
        frozen!("69facbc7-3859-4716-b627-5199571fb3cf"),
        "effects.token.keywords",
        "parameterized keyword",
    );
}

fn game(extra: &[(&str, &str)], cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for (name, raw) in extra {
        catalog.definitions.push(*lowered(name, raw));
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "source-host-witness")
        .step(TurnStep::PrecombatMain)
        .seats(3);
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

#[test]
fn cor4_a_departed_aura_pumps_its_last_known_noncreature_host() {
    // CR 608.2h, 704.5m: removing the animator makes the Aura fall off.
    // Its last host is still the same permanent. CR 208.3a keeps the pump
    // for when that permanent becomes a creature again.
    let mut g = game(
        &[
            ("Crown of Flames", CROWN_OF_FLAMES),
            (
                "Skilled Animator",
                frozen!("6e51a0b2-e07f-4c9d-b055-dd1dcd2e29d4"),
            ),
        ],
        &[
            ("Crown of Flames", 0, true),
            ("Sol Ring", 0, false),
            ("Skilled Animator", 0, true),
            ("Unsummon", 0, true),
            ("Island", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let ring = Driver::object(&g, 1);
    let animate = |g: &mut Game, mana| {
        Driver::cast(g, CardId(2));
        Driver::pay(g, mana);
        loop {
            let d = Driver::request(g, u64::MAX);
            let answer = match d.reason {
                Reason::Targets { .. } => d.targets(vec![ring]),
                Reason::Priority if g.state.rules.stack.is_empty() => break,
                Reason::Priority => mtg_witness::temporary::pass(&d),
                _ => panic!("unexpected animation decision {:?}", d.reason),
            };
            g.respond(d.player, d.id, answer).unwrap();
        }
    };
    animate(&mut g, &[4, 5, 6]);
    assert_eq!(pt(&g, ring), (5.into(), 5.into()));
    enchant(&mut g, 0, ring);
    activate(&mut g, 0, 0, vec![]);
    let animator = Driver::object(&g, 2);
    Driver::cast(&mut g, CardId(3));
    Driver::pick_object(&mut g, animator);
    Driver::pay(&mut g, &[9]);
    resolve_all(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(g.characteristics(ring).unwrap().power, None);
    assert!(g.state.rules.effects.iter().any(|effect| matches!(
        &effect.kind,
        ResolvedEffectKind::Continuous { targets, .. } if *targets == [ring]
    )));
    checked(&g);
    let snapshot = g.snapshot().unwrap();
    let mut restored = restore_snapshot(&g, &snapshot);
    animate(&mut restored, &[10, 11, 12]);
    assert_eq!(pt(&restored, ring), (6.into(), 5.into()));
    checked(&restored);
}

/// Lightning Bolt kills the host in response to Armor of Faith's pump. The
/// creature in the graveyard is a new object (CR 400.7), so the pump does
/// nothing; the Aura has gone too (CR 704.5m).
#[test]
fn a_host_that_left_is_not_pumped_again() {
    let mut g = game(
        &[("Armor of Faith", ARMOR_OF_FAITH)],
        &[
            ("Armor of Faith", 0, true),
            ("Grizzly Bears", 1, false),
            ("Lightning Bolt", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    enchant(&mut g, 0, bears);
    assert_eq!(pt(&g, bears), (Quantity::from(3), Quantity::from(3)));
    activate(&mut g, 0, 0, vec![]);
    Driver::cast(&mut g, CardId(2));
    mtg_witness::equipped::pay_to_priority(
        &mut g,
        u64::MAX,
        vec![TargetEntity::Object { object: bears }],
    );
    checked(&g);
    resolve_all(&mut g);
    let graveyard = |owner| Zone::Graveyard {
        owner: PlayerId(owner),
    };
    assert_eq!(g.current(Driver::object(&g, 1)).unwrap().zone, graveyard(1));
    assert_eq!(g.current(Driver::object(&g, 0)).unwrap().zone, graveyard(0));
    assert!(g.state.rules.effects.is_empty());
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

/// Sun Clasp is activated twice. The first resolution returns its host
/// to hand and the Aura goes to the graveyard (CR 704.5m); the second
/// finds that host is a new object in hand and does nothing (CR 400.7,
/// 608.2h).
#[test]
fn a_host_moved_by_its_aura_is_not_moved_again() {
    let mut g = game(
        &[("Sun Clasp", SUN_CLASP)],
        &[
            ("Sun Clasp", 0, true),
            ("Grizzly Bears", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    let bears = Driver::object(&g, 1);
    enchant(&mut g, 0, bears);
    activate(&mut g, 0, 0, vec![]);
    activate(&mut g, 0, 0, vec![]);
    checked(&g);
    resolve_all(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 1)).unwrap().zone,
        Zone::Hand { owner: PlayerId(0) }
    );
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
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

const FIREBREATHING: &str = frozen!("8603bf74-faab-4910-8e45-0f2e3b318efb");
const ADVENTURING_GEAR: &str = frozen!("17042684-7af4-43a6-88c7-885032cfb27c");
const LIVING_LANDS: &str = frozen!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d");
const NATURES_REVOLT: &str = frozen!("0df0503b-25e7-499b-a703-a867f2da790c");
const NATURALIZE: &str = frozen!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");

/// Firebreathing on a Forest that Living Lands animates. Naturalize
/// destroys Living Lands in response to the pump, and Firebreathing goes to
/// the graveyard (CR 704.5m). The pump resolves on the last-known host, a
/// land that is not a creature (CR 113.7a, 608.2h): the effect captures it
/// and changes nothing yet (CR 613.4). When Nature's Revolt makes the land a
/// creature again in the same turn, it is 2/2 plus +1/+0 (CR 611.2c).
#[test]
fn a_pump_captures_its_noncreature_host_until_it_is_a_creature_again() {
    let mut g = game(
        &[
            ("Firebreathing", FIREBREATHING),
            ("Living Lands", LIVING_LANDS),
            ("Nature's Revolt", NATURES_REVOLT),
            ("Naturalize", NATURALIZE),
        ],
        &[
            ("Firebreathing", 0, true),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Forest", 0, false),
            ("Living Lands", 0, false),
            ("Naturalize", 0, true),
            ("Nature's Revolt", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let forest = Driver::object(&g, 3);
    assert_eq!(pt(&g, forest), (1.into(), 1.into()));
    enchant(&mut g, 0, forest);
    activate(&mut g, 0, 0, vec![]);
    let living_lands = Driver::object(&g, 4);
    Driver::cast(&mut g, CardId(5));
    Driver::pick_object(&mut g, living_lands);
    Driver::pay(&mut g, &[7, 8]);
    resolve_all(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(g.characteristics(forest).unwrap().power, None);
    assert!(g.state.rules.effects.iter().any(|effect| matches!(
        &effect.kind,
        ResolvedEffectKind::Continuous { targets, .. } if *targets == [forest]
    )));
    checked(&g);
    Driver::cast(&mut g, CardId(6));
    Driver::pay(&mut g, &[9, 10, 11, 12, 13]);
    resolve_all(&mut g);
    assert_eq!(pt(&g, forest), (3.into(), 2.into()));
    checked(&g);
}

/// Adventuring Gear equips a Forest that Living Lands animates. A land
/// enters, and Naturalize destroys Living Lands in response to the landfall
/// trigger, so the Gear becomes unattached (CR 704.5n). The trigger has no
/// equipped creature to capture, so it creates no effect (CR 611.2c).
#[test]
fn an_unattached_equipment_pump_captures_nothing() {
    let mut g = game(
        &[
            ("Adventuring Gear", ADVENTURING_GEAR),
            ("Living Lands", LIVING_LANDS),
            ("Naturalize", NATURALIZE),
        ],
        &[
            ("Adventuring Gear", 0, false),
            ("Plains", 0, false),
            ("Forest", 0, false),
            ("Living Lands", 0, false),
            ("Naturalize", 0, true),
            ("Plains", 0, true),
            ("Forest", 0, false),
            ("Forest", 0, false),
        ],
    );
    let (gear, forest) = (Driver::object(&g, 0), Driver::object(&g, 2));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: gear,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![forest])).unwrap();
    resolve_all(&mut g);
    assert_eq!(
        g.current(gear).unwrap().attached_to,
        Some(AttachmentHost::Object(forest))
    );
    let plains = Driver::object(&g, 5);
    Driver::action(&mut g, Action::PlayLand { object: plains });
    assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
    assert_eq!(g.state.rules.stack.len(), 1);
    let living_lands = Driver::object(&g, 3);
    Driver::cast(&mut g, CardId(4));
    Driver::pick_object(&mut g, living_lands);
    Driver::pay(&mut g, &[6, 7]);
    resolve_all(&mut g);
    assert_eq!(g.current(gear).unwrap().attached_to, None);
    assert_eq!(g.characteristics(forest).unwrap().power, None);
    assert!(g.state.rules.effects.is_empty());
    checked(&g);
}

const LIGHTNING_SPEAR: &str = frozen!("2202faf1-5638-46bf-8bf4-91870b669717");
const BRIAR_SHIELD: &str = frozen!("9d437391-d476-4976-8714-6a1d3185ab52");

/// CR 201.5, 700.7: "this <noun>" names the source when the noun is a word
/// of its printed type line, a subtype included.
#[test]
fn this_noun_names_the_source_by_its_type_line() {
    let sacrifices_source = |definition: &mtg_contracts::Definition| {
        definition.activated.iter().any(|ability| {
            ability
                .cost
                .has_source_object_cost(mtg_contracts::ChosenCostAction::Sacrifice)
        })
    };
    for (name, raw) in [
        ("Lightning Spear", LIGHTNING_SPEAR),
        ("Briar Shield", BRIAR_SHIELD),
    ] {
        assert!(
            sacrifices_source(&lowered(name, raw)),
            "{name} sacrifices its source"
        );
    }
    let copter = frozen!("49136bdc-bc50-49a2-999a-1ef9c16ea130");
    assert!(mentions(&lowered("Smuggler's Copter", copter), Ref::Source));
}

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

/// Briar Shield and Armor of Faith enchant the same Grizzly Bears.
/// "Sacrifice this Aura" sacrifices Briar Shield, not the other Aura, and
/// its host still gets +3/+3 (CR 700.7, 113.7a, 608.2h).
#[test]
fn this_aura_sacrifices_the_activated_aura() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[
                ("Briar Shield", BRIAR_SHIELD),
                ("Armor of Faith", ARMOR_OF_FAITH),
            ],
            &[
                ("Briar Shield", 0, true),
                ("Armor of Faith", 0, true),
                ("Grizzly Bears", 0, false),
                ("Forest", 0, false),
                ("Plains", 0, false),
            ],
        );
        let bears = Driver::object(&g, 2);
        enchant(&mut g, 0, bears);
        enchant(&mut g, 1, bears);
        assert_eq!(pt(&g, bears), (4.into(), 4.into()));
        let ability = sacrifice_ability(&g, 0);
        let object = Driver::object(&g, 0);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index: ability },
            },
        );
        mtg_witness::equipped::pay_to_priority(&mut g, quantum, vec![]);
        checked(&g);
        mtg_witness::equipped::pay_and_resolve(&mut g, quantum, vec![]);
        assert_eq!(
            g.current(Driver::object(&g, 0)).unwrap().zone,
            Zone::Graveyard { owner: PlayerId(0) }
        );
        assert_eq!(
            g.current(Driver::object(&g, 1)).unwrap().attached_to,
            Some(AttachmentHost::Object(bears))
        );
        assert_eq!(pt(&g, bears), (6.into(), 6.into()));
        checked(&g);
    }
}

const WELL_WORN_SPATULA: &str = frozen!("3cc333a1-c854-4b7c-8002-910e48222371");

/// Well-Worn Spatula: "When this Equipment enters, you gain 2 life." With a
/// Spatula already on the battlefield, another Equipment (Lightning Spear)
/// entering triggers nothing, and a second Spatula entering triggers only
/// its own ability: the subject is the source, not any Equipment
/// (CR 700.7, 201.5, 603.6a).
#[test]
fn this_equipment_enters_triggers_only_for_the_source() {
    for quantum in [1, u64::MAX] {
        let mut g = game(
            &[
                ("Well-Worn Spatula", WELL_WORN_SPATULA),
                ("Lightning Spear", LIGHTNING_SPEAR),
            ],
            &[
                ("Well-Worn Spatula", 0, false),
                ("Lightning Spear", 0, true),
                ("Well-Worn Spatula", 0, true),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
                ("Mountain", 0, false),
            ],
        );
        let life = |g: &Game| g.state.rules.players[0].life.clone();
        let start = life(&g);
        Driver::cast(&mut g, CardId(1));
        mtg_witness::equipped::pay_and_resolve(&mut g, quantum, vec![]);
        assert_eq!(
            g.current(Driver::object(&g, 1)).unwrap().zone,
            Zone::Battlefield
        );
        assert_eq!(life(&g), start);
        checked(&g);
        Driver::cast(&mut g, CardId(2));
        mtg_witness::equipped::pay_and_resolve(&mut g, quantum, vec![]);
        assert_eq!(
            g.current(Driver::object(&g, 2)).unwrap().zone,
            Zone::Battlefield
        );
        let mut gained = start.clone();
        gained.add(&Quantity::from(2));
        assert_eq!(life(&g), gained);
        checked(&g);
    }
}

/// COR-10: Manacles of Decay enchants a Forest that Living Lands animates.
/// Naturalize destroys Living Lands in response to the {R} ability, and the
/// Aura goes to the graveyard (CR 704.5m). "Can't block" resolves on the
/// last-known host, a land that is not a creature, and still fixes that
/// object (CR 611.2c, 608.2h): being a creature matters only when it would
/// block (CR 509.1a). It applies once Nature's Revolt animates the land.
#[test]
fn cor10_a_combat_restriction_fixes_a_host_that_is_not_a_creature() {
    let mut cards = vec![
        ("Manacles of Decay", 0, true),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Mountain", 0, false),
        ("Forest", 0, false),
        ("Living Lands", 0, false),
        ("Naturalize", 0, true),
        ("Nature's Revolt", 0, true),
    ];
    cards.extend([("Forest", 0, false); 7]);
    let mut g = game(
        &[
            ("Manacles of Decay", MANACLES_OF_DECAY),
            ("Living Lands", LIVING_LANDS),
            ("Nature's Revolt", NATURES_REVOLT),
            ("Naturalize", NATURALIZE),
        ],
        &cards,
    );
    let forest = Driver::object(&g, 4);
    Driver::cast(&mut g, CardId(0));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![forest])).unwrap();
    Driver::pay(&mut g, &[1, 2]);
    resolve_all(&mut g);
    let cant_block = g.definition(CardId(0)).unwrap().activated.len() as u32 - 1;
    activate(&mut g, 0, cant_block, vec![]);
    let living_lands = Driver::object(&g, 5);
    Driver::cast(&mut g, CardId(6));
    Driver::pick_object(&mut g, living_lands);
    Driver::pay(&mut g, &[8, 9]);
    resolve_all(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 0)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(0) }
    );
    assert_eq!(g.characteristics(forest).unwrap().power, None);
    let restricted = |g: &Game| {
        g.state.rules.effects.iter().any(|effect| {
            matches!(
                &effect.kind,
                ResolvedEffectKind::CombatProhibition {
                    affects: CombatProhibitionScope::Target { target },
                    restriction: CombatRequirement::CantBlock,
                } if *target == forest
            )
        })
    };
    assert!(restricted(&g));
    checked(&g);
    Driver::cast(&mut g, CardId(7));
    Driver::pay(&mut g, &[10, 11, 12, 13, 14]);
    resolve_all(&mut g);
    assert_eq!(pt(&g, forest), (2.into(), 2.into()));
    assert!(restricted(&g));
    checked(&g);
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
