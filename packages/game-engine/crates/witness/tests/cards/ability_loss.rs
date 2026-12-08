//! current-cut witnesses for static ability loss, type replacement and
//! land type grants. CR 113.10, 205.1a-b, 205.3d, 205.4b, 302.6, 305.6-7,
//! 604.3a, 613.1d, 613.1f, 613.4a-b, 613.6, 613.7, 613.8, 614.12, 700.5.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Change, Scope, StaticEffect, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const KENRITHS_TRANSFORMATION: &str = record!("a492a323-df8a-40fd-bff0-50091baa7700");
const DARKSTEEL_MUTATION: &str = record!("05a4f8ff-49da-42af-add5-6248c4b0644b");
const COLOSSUS_HAMMER: &str = record!("8ec03b88-8d3a-4a32-8b7c-7da59b0c03d0");
const MYSTIC_SUBDUAL: &str = record!("fdd423d5-f19b-4bb2-98ca-75cc3c058d32");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const BLOOD_MOON: &str = record!("94fac5fe-97d5-4c12-a80c-8efff9d853ae");
const SONG_OF_THE_DRYADS: &str = record!("7c3944fa-7c86-4979-85a9-86196aa94594");
const ARCHETYPE_OF_IMAGINATION: &str = record!("a5458de0-0f61-49a3-a013-d90f92559809");
const HELIOD: &str = record!("4ea488b2-5ba0-4565-b928-570c8e03b926");
const TOXICRENE: &str = record!("fbfe98f0-110b-4d4b-9240-2767b08acf68");
const LIGHTFOOT_TECHNIQUE: &str = record!("601b7481-19fc-4779-950e-883a9a22aec3");
const LORD_OF_ATLANTIS: &str = record!("cc7f290f-ca00-4285-9bdb-4b4402444f30");
const KIORAS_FOLLOWER: &str = record!("22c044ad-77d7-4c93-953d-e2daa9686ff7");
const TARMOGOYF: &str = record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd");
const LLANOWAR_ELVES: &str = record!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
const KEIGA: &str = record!("521b1598-58c6-47a0-a7b3-021d70bf2b05");
const COMMAND_TOWER: &str = record!("0895c9b7-ae7d-4bb3-af17-3b75deb50a25");
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");
const CRUMBLING_NECROPOLIS: &str = record!("7190debf-708b-4f41-9714-0d0a5bd5a74e");
const HIVESTONE: &str = record!("72aeed80-653b-4c53-ba65-a339aad14b9a");
const NIBLIS_OF_DUSK: &str = record!("d14d41a5-6f38-43c7-b95c-b4a723002c20");
const DEEP_FREEZE: &str = record!("648aead4-dc0b-47bc-911c-8dcd2cfd32d3");
const RUSTED_RELIC: &str = record!("57b22bc3-23e8-4632-b10a-495fac5c77c7");
const LITHOFORM_BLIGHT: &str = record!("b256c311-e37d-4b3c-889c-85443e3d5e7e");
const TRUE_CONVICTION: &str = record!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7");
const REGRESS: &str = record!("2fa763ad-4d94-4c3a-a099-13ac22c09ce4");
const DARU_WARCHIEF: &str = record!("3fce53fb-6914-4f43-b46b-18ca32ab21b2");
const BLAZING_ARCHON: &str = record!("82a70e4c-01ed-4280-80e4-86cb2bf6e63d");
const URBORG: &str = record!("db6174d7-211d-4817-b8e4-8384594c83f9");
const NATURES_REVOLT: &str = record!("0df0503b-25e7-499b-a703-a867f2da790c");
const ENSOUL_ARTIFACT: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const LIGHTNING_GREAVES: &str = record!("ca204b66-8d0c-431a-8d34-282f7c2d17da");
const SKYBOX_FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");
const MIGHTSTONES_ANIMATION: &str = record!("de68a69a-0c4e-43b9-821d-2fe2269b5e48");
const LIVING_LANDS: &str = record!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d");
const YAVIMAYA: &str = record!("8dd5f5af-d2d8-4356-8617-8381081b930c");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const PRISMATIC_OMEN: &str = record!("d90882ae-6572-4214-8d9c-0bdfb75f9be2");
const DRYAD_OF_THE_ILYSIAN_GROVE: &str = record!("bdbde5d0-f5e4-44da-b27c-b4ad6f374cc9");
const NYLEAS_PRESENCE: &str = record!("93fe5eed-520f-467a-8e27-6f40eaa727e8");
const LEYLINE_OF_THE_GUILDPACT: &str = record!("6b2e6a51-b9e6-4848-b7d7-98f02f2b897f");
const ROGUES_PASSAGE: &str = record!("f29dc596-2121-4421-8463-15f6c2e8b9b3");

const ALL: &[&str] = &[
    KENRITHS_TRANSFORMATION,
    DARKSTEEL_MUTATION,
    COLOSSUS_HAMMER,
    MYSTIC_SUBDUAL,
    HUMILITY,
    BLOOD_MOON,
    SONG_OF_THE_DRYADS,
    ARCHETYPE_OF_IMAGINATION,
    HELIOD,
    TOXICRENE,
    LIGHTFOOT_TECHNIQUE,
    LORD_OF_ATLANTIS,
    KIORAS_FOLLOWER,
    TARMOGOYF,
    LLANOWAR_ELVES,
    KEIGA,
    COMMAND_TOWER,
    BREEDING_POOL,
    CRUMBLING_NECROPOLIS,
    HIVESTONE,
    NIBLIS_OF_DUSK,
    DARU_WARCHIEF,
    TRUE_CONVICTION,
    REGRESS,
    BLAZING_ARCHON,
    URBORG,
    NATURES_REVOLT,
    ENSOUL_ARTIFACT,
    LIGHTNING_GREAVES,
    SKYBOX_FERRY,
    MIGHTSTONES_ANIMATION,
    LIVING_LANDS,
    YAVIMAYA,
    TURN_TO_FROG,
    PRISMATIC_OMEN,
    DRYAD_OF_THE_ILYSIAN_GROVE,
    NYLEAS_PRESENCE,
    ROGUES_PASSAGE,
];

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen witness failed: {result:?}");
    };
    definition.validate().unwrap();
    definition_tiers(&definition).unwrap();
    *definition
}

fn unstarted(cards: &[(&str, u8, Zone)]) -> Game {
    unstarted_with(cards, |_| {})
}

fn unstarted_with(cards: &[(&str, u8, Zone)], edit: impl FnOnce(&mut Catalog)) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in ALL {
        let d = lowered(raw);
        if !catalog
            .definitions
            .iter()
            .any(|x| x.oracle_id == d.oracle_id)
        {
            catalog.definitions.push(d);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    edit(&mut catalog);
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "ability-loss-witness").step(TurnStep::PrecombatMain);
    for &(name, seat, zone) in cards {
        let zone = match zone {
            Zone::Hand { .. } => Zone::Hand {
                owner: PlayerId(seat),
            },
            Zone::Graveyard { .. } => Zone::Graveyard {
                owner: PlayerId(seat),
            },
            other => other,
        };
        board = board.card(name, seat, seat, zone);
    }
    Game::with_trace(board.libraries("Forest", 6).prepare(), TraceMode::Detailed)
}

fn game(cards: &[(&str, u8, Zone)]) -> Game {
    let mut game = unstarted(cards);
    Driver::request(&mut game, u64::MAX);
    game
}

const B: Zone = Zone::Battlefield;
const H: Zone = Zone::Hand { owner: PlayerId(0) };
const G: Zone = Zone::Graveyard { owner: PlayerId(0) };

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Answer targets with `targets`, pass priority and stop on an empty stack.
fn settle(g: &mut Game, targets: &[ObjectId]) {
    for _ in 0..64 {
        let r = Driver::request(g, u64::MAX);
        let answer = match &r.reason {
            Reason::Targets { .. } => r.entity_targets(
                targets
                    .iter()
                    .map(|object| TargetEntity::Object { object: *object })
                    .collect(),
            ),
            Reason::Priority
                if g.state.rules.stack.is_empty() && g.state.rules.pending_triggers.is_empty() =>
            {
                return checked(g);
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(r.candidates.len()).unwrap()).collect(),
            },
            x => panic!("settle {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("stack did not settle");
}

/// Cast card `spell` on `targets`, paying with the lands `mana`, and
/// resolve it.
fn cast_on(g: &mut Game, spell: u32, targets: &[ObjectId], mana: &[u32]) {
    Driver::cast(g, CardId(spell));
    if !targets.is_empty() {
        let r = Driver::request(g, u64::MAX);
        g.respond(
            r.player,
            r.id,
            r.entity_targets(
                targets
                    .iter()
                    .map(|object| TargetEntity::Object { object: *object })
                    .collect(),
            ),
        )
        .unwrap();
    }
    Driver::pay(g, mana);
    settle(g, &[]);
}

fn object(g: &Game, id: u32) -> ObjectId {
    Driver::object(g, id)
}

fn keywords(g: &Game, id: ObjectId) -> Vec<KeywordAbility> {
    g.visible_object(PlayerId(0), g.current(id).unwrap())
        .unwrap()
        .unwrap()
        .keywords
}

fn pt(g: &Game, id: ObjectId) -> (Quantity, Quantity) {
    let c = g.characteristics(id).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

fn q(value: i64) -> Quantity {
    Quantity::from(value)
}

fn can(g: &mut Game, action: Action<Rules>) -> bool {
    let r = Driver::request(g, u64::MAX);
    r.index(&Candidate::Action { action }).is_some()
}

fn continuous(d: &Definition) -> Vec<&[Change]> {
    d.static_abilities
        .iter()
        .filter_map(|a| match &a.effect {
            StaticEffect::Continuous { changes, .. } => Some(changes.as_slice()),
            _ => None,
        })
        .collect()
}

/// The printed sentences lower to one effect each, card types before
/// subtypes (CR 205.1a, 613.6).
#[test]
fn ability_loss_and_type_replacement_lower_exactly() {
    let kenrith = lowered(KENRITHS_TRANSFORMATION);
    assert_eq!(
        continuous(&kenrith),
        [&[
            Change::RemoveAllAbilities {
                except_own_grants: false
            },
            Change::SetCardTypes {
                kinds: vec![CardKind::Creature]
            },
            Change::Subtypes {
                op: mtg_contracts::kir::SubtypeOp::Set,
                family: mtg_contracts::kir::SubtypeFamily::Creature,
                subtypes: vec!["Elk".into()]
            },
            Change::SetColors {
                colors: mtg_contracts::kir::ColorsValue::Listed {
                    colors: vec![Color::G]
                }
            },
            Change::SetPowerToughness {
                power: Some(mtg_contracts::kir::Amount::fixed(3)),
                toughness: Some(mtg_contracts::kir::Amount::fixed(3))
            },
        ][..]]
    );
    let mutation = lowered(DARKSTEEL_MUTATION);
    assert!(
        continuous(&mutation)[0].contains(&Change::RemoveAllAbilities {
            except_own_grants: true
        })
    );
    assert!(continuous(&mutation)[0].contains(&Change::SetCardTypes {
        kinds: vec![CardKind::Creature, CardKind::Artifact]
    }));
    assert!(
        continuous(&lowered(COLOSSUS_HAMMER))[0].contains(&Change::RemoveKeywords {
            keywords: vec![KeywordAbility::Flying]
        })
    );
    let moon = lowered(BLOOD_MOON);
    assert!(matches!(&moon.static_abilities[0].effect,
        StaticEffect::Continuous { affects: Scope::Matching { .. }, changes, condition: None }
            if *changes == [Change::Subtypes { op: mtg_contracts::kir::SubtypeOp::Set, family: mtg_contracts::kir::SubtypeFamily::Land, subtypes: vec!["Mountain".into()] }]));
    let heliod = lowered(HELIOD);
    assert!(heliod.static_abilities.iter().any(|a| matches!(&a.effect,
        StaticEffect::Continuous { affects: Scope::Source, changes, condition: Some(_) }
            if *changes == [Change::RemoveCardTypes { kinds: vec![CardKind::Creature] }])));
    let archetype = lowered(ARCHETYPE_OF_IMAGINATION);
    assert!(continuous(&archetype)[1].contains(&Change::ForbidKeywords {
        keywords: vec![KeywordAbility::Flying]
    }));
    // Adding a color, a static animation that sets creature subtypes,
    // and removing every land type stay explicit gaps.
    for (raw, reason) in [
        (DEEP_FREEZE, "static:modifier:color-operation"),
        (RUSTED_RELIC, "static:modifier:type-operation"),
        (LITHOFORM_BLIGHT, "static:modifier:type-operands"),
    ] {
        let result = format!("{:?}", mtg_witness::compile_pinned(raw));
        assert!(
            result.contains("Unsupported") && result.contains(reason),
            "{result}"
        );
    }
}

/// CR 613.7: a grant after "loses all abilities" survives it; a grant
/// before it does not. The printed flying is earlier than either, and the
/// Aura's own type, color and base P/T changes persist (CR 613.6).
#[test]
fn later_grant_beats_earlier_loss() {
    // Kenrith's Transformation, then Lightfoot Technique.
    let mut g = game(&[
        ("Keiga, the Tide Star", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Lightfoot Technique", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let keiga = object(&g, 0);
    assert!(keywords(&g, keiga).contains(&KeywordAbility::Flying));
    cast_on(&mut g, 1, &[keiga], &[3, 4]);
    let c = g.characteristics(keiga).unwrap();
    assert_eq!(c.kind, CardKind::Creature);
    assert!(c.additional_types.is_empty());
    assert_eq!(c.subtypes, vec!["Elk".to_string()]);
    assert_eq!(c.colors, vec![Color::G]);
    assert!(c.legendary, "CR 205.4b: supertypes stay");
    assert_eq!(pt(&g, keiga), (q(3), q(3)));
    assert!(keywords(&g, keiga).is_empty());
    cast_on(&mut g, 2, &[keiga], &[5, 6]);
    let now = keywords(&g, keiga);
    assert!(now.contains(&KeywordAbility::Flying) && now.contains(&KeywordAbility::Indestructible));
    assert_eq!(pt(&g, keiga), (q(4), q(4)));

    // Lightfoot Technique, then Kenrith's Transformation.
    let mut g = game(&[
        ("Grizzly Bears", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Lightfoot Technique", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let bears = object(&g, 0);
    cast_on(&mut g, 2, &[bears], &[5, 6]);
    assert!(keywords(&g, bears).contains(&KeywordAbility::Flying));
    cast_on(&mut g, 1, &[bears], &[3, 4]);
    assert!(keywords(&g, bears).is_empty());
    // The counter still applies in layer 7c over the Elk's base 3/3.
    assert_eq!(pt(&g, bears), (q(4), q(4)));
}

/// CR 613.1f, 613.8a: a lord that loses its abilities stops granting its
/// anthem and keyword; its triggered and activated abilities stop too.
#[test]
fn lord_loses_its_anthem_and_abilities_stop() {
    let mut g = game(&[
        ("Lord of Atlantis", 0, B),
        ("Kiora's Follower", 0, B),
        ("Mystic Subdual", 0, H),
        ("Island", 0, B),
        ("Island", 0, B),
    ]);
    let (lord, follower) = (object(&g, 0), object(&g, 1));
    assert_eq!(pt(&g, follower), (q(3), q(3)));
    assert!(keywords(&g, follower).contains(&KeywordAbility::Islandwalk));
    cast_on(&mut g, 2, &[lord], &[3, 4]);
    assert_eq!(pt(&g, follower), (q(2), q(2)));
    assert!(keywords(&g, follower).is_empty());
    assert_eq!(pt(&g, lord), (q(0), q(2)));
    // The follower keeps its own activated ability.
    assert!(can(
        &mut g,
        Action::ActivateAbility {
            object: follower,
            ability: ActivatedAbilityIdentity::Printed { index: 0 }
        }
    ));

    let mut g = game(&[
        ("Kiora's Follower", 0, B),
        ("Llanowar Elves", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Kenrith's Transformation", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let (follower, elves) = (object(&g, 0), object(&g, 1));
    assert_eq!(g.mana_abilities(elves).unwrap(), vec![Color::G]);
    cast_on(&mut g, 2, &[follower], &[4, 5]);
    cast_on(&mut g, 3, &[elves], &[6, 7]);
    assert!(!can(
        &mut g,
        Action::ActivateAbility {
            object: follower,
            ability: ActivatedAbilityIdentity::Printed { index: 0 }
        }
    ));
    assert!(!can(&mut g, Action::ActivateMana { object: elves }));
    assert!(g.mana_abilities(elves).unwrap().is_empty());
}

/// CR 603.2, 113.10: prowess triggers on the Aura's own cast, then the
/// creature has no triggered ability left to trigger.
#[test]
fn lost_triggered_abilities_do_not_trigger() {
    let mut g = game(&[
        ("Niblis of Dusk", 0, B),
        ("Grizzly Bears", 0, B),
        ("Mystic Subdual", 0, H),
        ("Lightfoot Technique", 0, H),
        ("Island", 0, B),
        ("Island", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let (niblis, bears) = (object(&g, 0), object(&g, 1));
    // Prowess (+1/+1) and Mystic Subdual (-2/-0) both apply this turn.
    cast_on(&mut g, 2, &[niblis], &[4, 5]);
    assert!(keywords(&g, niblis).is_empty());
    assert_eq!(pt(&g, niblis), (q(1), q(2)));
    Driver::cast(&mut g, CardId(3));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(
        r.player,
        r.id,
        r.entity_targets(vec![TargetEntity::Object { object: bears }]),
    )
    .unwrap();
    Driver::pay(&mut g, &[6, 7]);
    assert!(g.state.rules.pending_triggers.is_empty());
    assert_eq!(g.state.rules.stack.len(), 1);
    settle(&mut g, &[]);
    assert_eq!(pt(&g, niblis), (q(1), q(2)));
}

/// CR 604.3a, 613.4a, 208.2a: a removed characteristic-defining ability no
/// longer defines the stat, so Tarmogoyf keeps its printed 0/1.
#[test]
fn removed_cda_leaves_printed_stats() {
    let mut g = game(&[
        ("Tarmogoyf", 0, B),
        ("Mystic Subdual", 0, H),
        ("Island", 0, B),
        ("Island", 0, B),
        ("Grizzly Bears", 0, G),
        ("Forest", 0, G),
        ("Lightfoot Technique", 0, G),
    ]);
    let goyf = object(&g, 0);
    assert_eq!(pt(&g, goyf), (q(3), q(4)));
    cast_on(&mut g, 1, &[goyf], &[2, 3]);
    // Mystic Subdual itself adds nothing to the graveyard.
    assert_eq!(pt(&g, goyf), (q(-2), q(1)));
}

/// CR 305.7: Blood Moon makes nonbasic lands Mountains: they lose their
/// rules-text mana abilities and tap for {R}; a basic land is unchanged.
/// CR 614.12: an entering nonbasic land lacks its own entry replacements.
#[test]
fn blood_moon_replaces_land_types_and_mana() {
    let mut g = game(&[
        ("Command Tower", 0, B),
        ("Breeding Pool", 0, B),
        ("Forest", 0, B),
        ("Mountain", 0, B),
        ("Mountain", 0, B),
        ("Blood Moon", 0, H),
        ("Crumbling Necropolis", 0, H),
    ]);
    let (tower, pool, forest) = (object(&g, 0), object(&g, 1), object(&g, 2));
    assert_eq!(g.mana_abilities(pool).unwrap(), vec![Color::G, Color::U]);
    cast_on(&mut g, 5, &[], &[2, 3, 4]);
    for land in [tower, pool] {
        let c = g.characteristics(land).unwrap();
        assert_eq!(c.subtypes, vec!["Mountain".to_string()]);
        assert_eq!(g.mana_abilities(land).unwrap(), vec![Color::R]);
    }
    assert_eq!(g.mana_abilities(forest).unwrap(), vec![Color::G]);
    let necropolis = object(&g, 6);
    Driver::action(&mut g, Action::PlayLand { object: necropolis });
    let r = Driver::request(&mut g, u64::MAX);
    assert_eq!(r.reason, Reason::Priority, "no entry choice is offered");
    let necropolis = g.object_id(CardId(6)).unwrap();
    assert_eq!(g.current(necropolis).unwrap().zone, Zone::Battlefield);
    assert!(!g.current(necropolis).unwrap().tapped);
    assert_eq!(g.mana_abilities(necropolis).unwrap(), vec![Color::R]);
    settle(&mut g, &[]);
}

/// CR 613.8a: Song of the Dryads makes a creature a land, which changes
/// what Blood Moon applies to, so Blood Moon waits for it and the
/// permanent is a Mountain despite the later Aura. On a nonbasic land
/// the effects are independent and the later timestamp wins.
#[test]
fn blood_moon_depends_on_song_of_the_dryads() {
    let mut g = game(&[
        ("Keiga, the Tide Star", 1, B),
        ("Command Tower", 1, B),
        ("Blood Moon", 0, B),
        ("Song of the Dryads", 0, H),
        ("Song of the Dryads", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let (keiga, tower) = (object(&g, 0), object(&g, 1));
    cast_on(&mut g, 3, &[keiga], &[5, 6, 7]);
    let c = g.characteristics(keiga).unwrap();
    assert_eq!(
        (c.kind, c.additional_types.clone()),
        (CardKind::Land, vec![])
    );
    assert_eq!(c.subtypes, vec!["Mountain".to_string()]);
    assert!(c.colors.is_empty() && c.power.is_none());
    assert!(keywords(&g, keiga).is_empty());
    assert_eq!(g.mana_abilities(keiga).unwrap(), vec![Color::R]);
    cast_on(&mut g, 4, &[tower], &[8, 9, 10]);
    assert_eq!(
        g.characteristics(tower).unwrap().subtypes,
        vec!["Forest".to_string()]
    );
    assert_eq!(g.mana_abilities(tower).unwrap(), vec![Color::G]);
}

/// CR 205.1b: "in addition to its other creature types" keeps the Elk;
/// a later replacement removes the earlier addition (CR 613.7).
#[test]
fn additive_and_replacing_creature_types_follow_timestamps() {
    let mut g = game(&[
        ("Grizzly Bears", 0, B),
        ("Hivestone", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let bears = object(&g, 0);
    assert!(g.characteristics(bears).unwrap().has_subtype("Sliver"));
    cast_on(&mut g, 2, &[bears], &[3, 4]);
    assert_eq!(
        g.characteristics(bears).unwrap().subtypes,
        vec!["Elk".to_string()]
    );

    let mut g = game(&[
        ("Grizzly Bears", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Hivestone", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let bears = object(&g, 0);
    cast_on(&mut g, 1, &[bears], &[3, 4]);
    cast_on(&mut g, 2, &[], &[5, 6]);
    let c = g.characteristics(bears).unwrap();
    assert!(c.has_subtype("Elk") && c.has_subtype("Sliver"));
}

/// CR 613.1f: Humility removes every creature's abilities, lords' grants
/// included, sets base 1/1, and a later resolved grant still applies.
#[test]
fn humility_and_later_grants() {
    let mut g = game(&[
        ("Lord of Atlantis", 0, B),
        ("Kiora's Follower", 0, B),
        ("Keiga, the Tide Star", 0, B),
        ("Tarmogoyf", 0, B),
        ("Humility", 0, H),
        ("Lightfoot Technique", 0, H),
        ("Plains", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let [lord, follower, keiga, goyf] = [0, 1, 2, 3].map(|i| object(&g, i));
    cast_on(&mut g, 4, &[], &[6, 7, 8, 9]);
    for creature in [lord, follower, keiga, goyf] {
        assert_eq!(pt(&g, creature), (q(1), q(1)));
        assert!(keywords(&g, creature).is_empty());
    }
    cast_on(&mut g, 5, &[keiga], &[10, 11]);
    assert!(keywords(&g, keiga).contains(&KeywordAbility::Flying));
    assert_eq!(pt(&g, keiga), (q(2), q(2)));
}

/// CR 613.1f: "can't have or gain flying" applies whatever the timestamp,
/// and the Archetype's own grant reaches only its controller's creatures.
#[test]
fn archetype_forbids_later_grants() {
    let mut g = game(&[
        ("Archetype of Imagination", 0, B),
        ("Grizzly Bears", 0, B),
        ("Keiga, the Tide Star", 1, B),
        ("Lightfoot Technique", 0, H),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let (bears, keiga) = (object(&g, 1), object(&g, 2));
    assert!(keywords(&g, bears).contains(&KeywordAbility::Flying));
    assert!(!keywords(&g, keiga).contains(&KeywordAbility::Flying));
    cast_on(&mut g, 3, &[keiga], &[4, 5]);
    let now = keywords(&g, keiga);
    assert!(now.contains(&KeywordAbility::Indestructible));
    assert!(!now.contains(&KeywordAbility::Flying));
}

/// CR 700.5, 205.1a: below five devotion Heliod is no creature (and so no
/// God), while its other static still grants vigilance.
#[test]
fn heliod_is_a_creature_only_with_devotion() {
    let g = game(&[("Heliod, God of the Sun", 0, B), ("Daru Warchief", 0, B)]);
    let (heliod, angel) = (object(&g, 0), object(&g, 1));
    let c = g.characteristics(heliod).unwrap();
    assert_eq!(
        (c.kind, c.additional_types.clone()),
        (CardKind::Enchantment, vec![])
    );
    assert!(c.legendary && c.subtypes.is_empty() && c.power.is_none());
    assert!(keywords(&g, angel).contains(&KeywordAbility::Vigilance));
    checked(&g);
    let g = game(&[
        ("Heliod, God of the Sun", 0, B),
        ("Daru Warchief", 0, B),
        ("Blazing Archon", 0, B),
    ]);
    let heliod = object(&g, 0);
    let c = g.characteristics(heliod).unwrap();
    assert!(c.has_type(CardKind::Creature) && c.has_subtype("God"));
    assert_eq!(pt(&g, heliod), (q(5), q(6)));
    checked(&g);
}

/// CR 305.6, 613.1f: Toxicrene's lands lose their intrinsic mana abilities
/// and keep the one it grants.
#[test]
fn toxicrene_replaces_land_mana() {
    let g = game(&[
        ("Toxicrene", 0, B),
        ("Forest", 0, B),
        ("Command Tower", 0, B),
    ]);
    for land in [object(&g, 1), object(&g, 2)] {
        assert_eq!(
            g.mana_abilities(land).unwrap(),
            vec![Color::W, Color::U, Color::B, Color::R, Color::G]
        );
    }
    checked(&g);
}

/// Toxicrene carrying `donor`'s static abilities in place of its own, so a
/// creature that Turn to Frog can target is the static's source.
fn grafted(donor: &str, cards: &[(&str, u8, Zone)]) -> Game {
    let statics = lowered(donor).static_abilities;
    let toxicrene = lowered(TOXICRENE).oracle_id;
    let mut g = unstarted_with(cards, |catalog| {
        let d = catalog
            .definitions
            .iter_mut()
            .find(|d| d.oracle_id == toxicrene)
            .unwrap();
        d.static_abilities = statics;
        d.capabilities = d.requirements();
    });
    Driver::request(&mut g, u64::MAX);
    g
}

/// CR 613.6, 613.8a: Turn to Frog on Toxicrene removes the ability that
/// would remove the lands' abilities, so it applies first and the lands
/// keep their own mana abilities.
#[test]
fn toxicrene_that_loses_its_abilities_leaves_land_mana() {
    let mut g = game(&[
        ("Toxicrene", 0, B),
        ("Forest", 0, B),
        ("Turn to Frog", 0, H),
        ("Island", 0, B),
        ("Island", 0, B),
    ]);
    let (toxicrene, forest) = (object(&g, 0), object(&g, 1));
    assert_eq!(g.mana_abilities(forest).unwrap().len(), 5);
    Driver::cast(&mut g, CardId(2));
    let r = Driver::request(&mut g, u64::MAX);
    let answer = r.entity_targets(vec![TargetEntity::Object { object: toxicrene }]);
    g.respond(r.player, r.id, answer).unwrap();
    // Each Island taps for any color under Toxicrene.
    for island in [3, 4] {
        let r = Driver::request(&mut g, u64::MAX);
        let action = Action::ActivateMana {
            object: object(&g, island),
        };
        let source = r.index(&Candidate::Action { action }).unwrap();
        g.respond(
            r.player,
            r.id,
            Answer::Pay {
                pay: PayAnswer::Activate { source },
            },
        )
        .unwrap();
        let r = Driver::request(&mut g, u64::MAX);
        let blue = r.pick_one(&Candidate::Color { color: Color::U }).unwrap();
        g.respond(r.player, r.id, blue).unwrap();
    }
    mtg_witness::equipped::pay_to_priority(&mut g, u64::MAX, vec![]);
    settle(&mut g, &[]);
    assert_eq!(g.mana_abilities(forest).unwrap(), vec![Color::G]);
    assert_eq!(pt(&g, toxicrene), (q(1), q(1)));
}

/// CR 613.6: a static that starts in layer 4 keeps applying all of its
/// parts, 7b included, while a resolved effect removes its source's
/// abilities, in this and every later derivation.
#[test]
fn a_layer_4_static_outlasts_a_resolved_removal_on_its_source() {
    let mut g = grafted(
        LIVING_LANDS,
        &[
            ("Toxicrene", 0, B),
            ("Forest", 0, B),
            ("Turn to Frog", 0, H),
            ("Island", 0, B),
            ("Island", 0, B),
        ],
    );
    let (source, forest) = (object(&g, 0), object(&g, 1));
    let animated = |g: &Game| {
        g.characteristics(forest)
            .unwrap()
            .has_type(CardKind::Creature)
            && pt(g, forest) == (q(1), q(1))
    };
    assert!(animated(&g));
    cast_on(&mut g, 2, &[source], &[3, 4]);
    assert!(animated(&g));
    assert!(animated(&restored(&g)));
}

/// CR 613.8a: a static that starts in layer 6 (Humility's shape) applies
/// neither part once a resolved effect removes its source's abilities;
/// a lord's anthem on such a source stops too.
#[test]
fn a_layer_6_static_ends_with_a_resolved_removal_on_its_source() {
    let mut g = grafted(
        HUMILITY,
        &[
            ("Toxicrene", 0, B),
            ("Keiga, the Tide Star", 1, B),
            ("Turn to Frog", 0, H),
            ("Island", 0, B),
            ("Island", 0, B),
        ],
    );
    let (source, keiga) = (object(&g, 0), object(&g, 1));
    assert_eq!(pt(&g, keiga), (q(1), q(1)));
    assert!(keywords(&g, keiga).is_empty());
    cast_on(&mut g, 2, &[source], &[3, 4]);
    assert_eq!(pt(&g, keiga), (q(5), q(5)));
    assert!(keywords(&g, keiga).contains(&KeywordAbility::Flying));

    let mut g = game(&[
        ("Lord of Atlantis", 0, B),
        ("Kiora's Follower", 0, B),
        ("Turn to Frog", 0, H),
        ("Island", 0, B),
        ("Island", 0, B),
    ]);
    let (lord, follower) = (object(&g, 0), object(&g, 1));
    assert_eq!(pt(&g, follower), (q(3), q(3)));
    cast_on(&mut g, 2, &[lord], &[3, 4]);
    assert_eq!(pt(&g, follower), (q(2), q(2)));
    assert!(keywords(&g, follower).is_empty());
}

/// Darksteel Mutation keeps the indestructible it grants and removes the
/// rest; the object is an Insect artifact creature 0/1 (CR 205.1a).
#[test]
fn darksteel_mutation_keeps_its_own_grant() {
    let mut g = game(&[
        ("Keiga, the Tide Star", 1, B),
        ("Darksteel Mutation", 0, H),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let keiga = object(&g, 0);
    cast_on(&mut g, 1, &[keiga], &[2, 3]);
    let c = g.characteristics(keiga).unwrap();
    assert!(c.has_type(CardKind::Artifact) && c.has_type(CardKind::Creature));
    assert_eq!(c.subtypes, vec!["Insect".to_string()]);
    assert_eq!(pt(&g, keiga), (q(0), q(1)));
    assert_eq!(keywords(&g, keiga), vec![KeywordAbility::Indestructible]);
}

/// A snapshot keeps each grant's place in the timestamp order (CR 613.7b).
fn restored(g: &Game) -> Game {
    restore_snapshot(g, &g.snapshot().unwrap())
}

#[test]
fn keyword_grant_order_survives_restore() {
    // Loss, then a later grant: the restored game still has flying.
    let mut g = game(&[
        ("Grizzly Bears", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Lightfoot Technique", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let bears = object(&g, 0);
    cast_on(&mut g, 1, &[bears], &[3, 4]);
    cast_on(&mut g, 2, &[bears], &[5, 6]);
    let r = restored(&g);
    assert!(keywords(&r, bears).contains(&KeywordAbility::Flying));
    assert_eq!(keywords(&r, bears), keywords(&g, bears));
    // An active grant saved before the loss is still removed by it.
    let mut g = game(&[
        ("Grizzly Bears", 0, B),
        ("Kenrith's Transformation", 0, H),
        ("Lightfoot Technique", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let bears = object(&g, 0);
    cast_on(&mut g, 2, &[bears], &[5, 6]);
    let mut r = restored(&g);
    assert!(keywords(&r, bears).contains(&KeywordAbility::Flying));
    cast_on(&mut r, 1, &[bears], &[3, 4]);
    assert!(keywords(&r, bears).is_empty());
}

/// CR 613.8a-c: dependency is decided across the battlefield. The first
/// Song applies before the second by timestamp; Blood Moon depends on the
/// second (it makes a creature a land), so it applies last and both
/// enchanted permanents are Mountains.
#[test]
fn blood_moon_waits_for_every_song() {
    let mut g = game(&[
        ("Blood Moon", 0, B),
        ("Command Tower", 1, B),
        ("Grizzly Bears", 1, B),
        ("Song of the Dryads", 0, H),
        ("Song of the Dryads", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let (tower, bears) = (object(&g, 1), object(&g, 2));
    cast_on(&mut g, 3, &[tower], &[5, 6, 7]);
    assert_eq!(g.mana_abilities(tower).unwrap(), vec![Color::G]);
    cast_on(&mut g, 4, &[bears], &[8, 9, 10]);
    for permanent in [tower, bears] {
        let c = g.characteristics(permanent).unwrap();
        assert_eq!(c.subtypes, vec!["Mountain".to_string()]);
        assert_eq!(g.mana_abilities(permanent).unwrap(), vec![Color::R]);
    }
}

/// CR 205.1a, 704.5p: an Equipment that becomes a land is no longer an
/// Equipment and becomes unattached; it grants nothing again until it is
/// re-equipped after the Song leaves.
#[test]
fn former_equipment_becomes_unattached() {
    let mut cards = vec![
        ("Colossus Hammer", 0, B),
        ("Grizzly Bears", 0, B),
        ("Song of the Dryads", 0, H),
        ("Regress", 0, H),
    ];
    cards.extend([("Forest", 0, B); 11]);
    cards.extend([("Island", 0, B); 3]);
    let mut g = game(&cards);
    let (hammer, bears) = (object(&g, 0), object(&g, 1));
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: hammer,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(r.player, r.id, r.targets(vec![bears])).unwrap();
    Driver::pay(&mut g, &[4, 5, 6, 7, 8, 9, 10, 11]);
    settle(&mut g, &[]);
    assert_eq!(
        g.current(hammer).unwrap().attached_to,
        Some(AttachmentHost::Object(bears))
    );
    assert_eq!(pt(&g, bears), (q(12), q(12)));
    cast_on(&mut g, 2, &[hammer], &[12, 13, 14]);
    let c = g.characteristics(hammer).unwrap();
    assert_eq!(
        (c.kind, c.subtypes.clone()),
        (CardKind::Land, vec!["Forest".to_string()])
    );
    assert_eq!(g.current(hammer).unwrap().attached_to, None);
    assert_eq!(pt(&g, bears), (q(2), q(2)));
    let song = object(&g, 2);
    cast_on(&mut g, 3, &[song], &[15, 16, 17]);
    assert!(g.characteristics(hammer).unwrap().has_subtype("Equipment"));
    assert_eq!(g.current(hammer).unwrap().attached_to, None);
    assert_eq!(pt(&g, bears), (q(2), q(2)));
}

/// CR 613.7m: simultaneous timestamps go in APNAP order. Setup permanents
/// share one timestamp; True Conviction's source is untouched by Humility,
/// so only the order decides whether its grant survives.
#[test]
fn simultaneous_timestamps_follow_apnap_or_reject() {
    // The active player's True Conviction is earlier; Humility removes it.
    let g = game(&[
        ("True Conviction", 0, B),
        ("Grizzly Bears", 0, B),
        ("Humility", 1, B),
    ]);
    assert!(keywords(&g, object(&g, 1)).is_empty());
    checked(&g);
    // The active player's Humility is earlier; the later grant survives.
    let g = game(&[
        ("Humility", 0, B),
        ("True Conviction", 1, B),
        ("Grizzly Bears", 1, B),
    ]);
    let bears = object(&g, 2);
    let now = keywords(&g, bears);
    assert!(now.contains(&KeywordAbility::DoubleStrike) && now.contains(&KeywordAbility::Lifelink));
    assert_eq!(pt(&g, bears), (q(1), q(1)));
    checked(&g);
    // One controller's simultaneous objects need that player's order, which
    // no decision asks: the next stabilization rejects the state.
    let mut g = game(&[
        ("Humility", 0, B),
        ("True Conviction", 0, B),
        ("Grizzly Bears", 0, B),
        ("Lightfoot Technique", 0, H),
        ("Plains", 0, B),
        ("Plains", 0, B),
    ]);
    let bears = object(&g, 2);
    Driver::cast(&mut g, CardId(3));
    let r = Driver::request(&mut g, u64::MAX);
    g.respond(
        r.player,
        r.id,
        r.entity_targets(vec![TargetEntity::Object { object: bears }]),
    )
    .unwrap();
    Driver::pay(&mut g, &[4, 5]);
    let mut result = Driver::settle(&mut g, u64::MAX);
    for _ in 0..8 {
        let Advance::AwaitingDecision(r) = &result else {
            break;
        };
        let answer = mtg_witness::temporary::pass(r);
        g.respond(r.player, r.id, answer).unwrap();
        result = Driver::settle(&mut g, u64::MAX);
    }
    assert!(
        matches!(&result, Advance::Fault(reason) if reason.contains("613.7m")),
        "{result:?}"
    );
}

/// Pass priority (declaring no attackers) until `player` is active.
fn until_active(g: &mut Game, player: PlayerId) {
    for _ in 0..200 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.active == Some(player) && r.reason == Reason::Priority {
            return checked(g);
        }
        let answer = match r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![]),
            ref reason => panic!("unexpected turn boundary {reason:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("turn did not pass");
}

/// CR 613.7m: the APNAP order of simultaneous timestamps is fixed when they
/// are assigned, so it does not change when another player becomes active.
#[test]
fn simultaneous_timestamp_order_survives_the_turn() {
    let mut g = game(&[
        ("Humility", 0, B),
        ("True Conviction", 1, B),
        ("Grizzly Bears", 1, B),
    ]);
    let bears = object(&g, 2);
    let granted = |g: &Game| {
        let now = keywords(g, bears);
        now.contains(&KeywordAbility::DoubleStrike) && now.contains(&KeywordAbility::Lifelink)
    };
    assert!(granted(&g));
    until_active(&mut g, PlayerId(1));
    assert!(granted(&g));
    assert!(granted(&restored(&g)));
}

/// Attach the setup Aura `aura` to `host` as if it had entered attached
/// with every other setup permanent (one shared timestamp).
fn forge_attached(g: &mut Game, aura: ObjectId, host: ObjectId) {
    let rules = &mut g.state.rules;
    let o = rules.objects.get_mut(&aura.card).unwrap();
    o.attached_to = Some(AttachmentHost::Object(host));
    o.attachment_timestamp = Some(1);
}

/// CR 613.4b, 613.7m: simultaneous base power and toughness setters of
/// different controllers apply in APNAP order; one controller's conflict
/// needs that player's order and rejects.
#[test]
fn simultaneous_base_pt_setters_follow_apnap() {
    for (humility, aura, expected) in [(0, 1, 3), (1, 0, 1)] {
        let mut g = unstarted(&[
            ("Humility", humility, B),
            ("Kenrith's Transformation", aura, B),
            ("Grizzly Bears", aura, B),
        ]);
        let (kenrith, bears) = (object(&g, 1), object(&g, 2));
        forge_attached(&mut g, kenrith, bears);
        Driver::request(&mut g, u64::MAX);
        assert_eq!(
            pt(&g, bears),
            (q(expected), q(expected)),
            "Humility seat {humility}"
        );
        assert!(keywords(&g, bears).is_empty());
        // A forged board has no replay journal to restore from.
        g.validate_state().unwrap();
    }
    let mut g = unstarted(&[
        ("Humility", 0, B),
        ("Kenrith's Transformation", 0, B),
        ("Grizzly Bears", 0, B),
    ]);
    let (kenrith, bears) = (object(&g, 1), object(&g, 2));
    forge_attached(&mut g, kenrith, bears);
    let err = g.characteristics(bears).unwrap_err();
    assert!(err.contains("simultaneous"), "{err}");
}

/// CR 613.7m: one simultaneous battlefield move orders interacting layer-6
/// effects by APNAP, even when the nonactive player's event is applied first.
#[test]
fn pre_e2_entering_statics_share_time_and_use_apnap() {
    for (humility, conviction, granted) in [(0, 1, true), (1, 0, false)] {
        let initial = unstarted(&[
            ("Humility", humility, G),
            ("True Conviction", conviction, G),
            ("Grizzly Bears", conviction, B),
        ]);
        let mut expected = None;
        for mode in [
            TraceMode::Off,
            TraceMode::Compact,
            TraceMode::Stream,
            TraceMode::Detailed,
        ] {
            for quantum in [1, u64::MAX] {
                let mut g = Game::with_trace(initial.prepared.as_ref().clone(), mode);
                Driver::request(&mut g, quantum);
                assert_recoverable((&g).into());
                let mut ids = [0, 1];
                ids.sort_by_key(|id| if *id == 0 { humility } else { conviction });
                ids.reverse();
                let occurrences = ids.map(|id| ProposedEvent::Move {
                    object: object(&g, id),
                    destination: Zone::Battlefield,
                });
                g.commit_batch(
                    BatchCause::Fixture,
                    EventGroup::Simultaneous {
                        occurrences: occurrences.into(),
                    },
                )
                .unwrap();
                let hold = |g: &Game| {
                    let rows = [0, 1].map(|id| g.object_before(object(g, id)).unwrap());
                    assert_eq!(rows[0].keyword_timestamp, rows[1].keyword_timestamp);
                    assert_eq!(
                        [rows[0].keyword_rank, rows[1].keyword_rank],
                        [humility, conviction]
                    );
                    let bears = object(g, 2);
                    assert_eq!(
                        keywords(g, bears).contains(&KeywordAbility::DoubleStrike),
                        granted
                    );
                };
                hold(&g);
                let (restored, _) =
                    Game::read_snapshot(initial.prepared.as_ref().clone(), &g.snapshot().unwrap())
                        .unwrap();
                hold(&restored.fork());
                let digest = g.state_digest().unwrap();
                assert_eq!(expected.get_or_insert_with(|| digest.clone()), &digest);
            }
        }
    }
}

/// CR 614.12 and 700.5: the same layer evaluator sees Heliod's prospective
/// type-changing static and the prior devotion. Actual entry adds Heliod's pip.
#[test]
fn pre_e2_prospective_heliod_reads_prior_devotion_without_disclosing_his_hand() {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend([lowered(HELIOD), lowered(HUMILITY)]);
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let prepared = Board::new(catalog, "prospective-devotion-privacy")
        .step(TurnStep::PrecombatMain)
        .card("Heliod, God of the Sun", 0, 0, H)
        .card("Humility", 0, 0, B)
        .card("Humility", 0, 0, B)
        .card("Plains", 0, 0, B)
        .card("Plains", 0, 0, B)
        .card("Plains", 0, 0, B)
        .card("Plains", 0, 0, B)
        .libraries("Forest", 6)
        .prepare();
    let mut g = Game::new(prepared);
    Driver::request(&mut g, u64::MAX);
    let heliod = object(&g, 0);
    let digest = g.state_digest().unwrap();
    assert!(
        g.characteristics(heliod)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    let prospect = g.prospective_characteristics(heliod, PlayerId(0)).unwrap();
    assert!(prospect.has_type(CardKind::Enchantment));
    assert!(!prospect.has_type(CardKind::Creature));
    assert_eq!(g.state_digest().unwrap(), digest);
    for seat in 0..4 {
        let QueryResult::Complete(QueryValue::Observation(view)) =
            g.observe(PlayerId(seat), Budget::unlimited())
        else {
            panic!("missing seat observation");
        };
        assert_eq!(
            view.view
                .objects
                .iter()
                .any(|row| row.oracle_id == lowered(HELIOD).oracle_id),
            seat == 0,
        );
    }
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[3, 4, 5, 6]);
    settle(&mut g, &[]);
    let heliod = object(&g, 0);
    assert!(
        g.characteristics(heliod)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(pt(&g, heliod), (q(1), q(1)));
    assert_recoverable((&g).into());
}

/// CR 303.4f, 614.12: both Auras choose their host from the prior board.
/// Song changes its type only once both have entered, then CR 704.5m
/// removes Mystic Subdual, which can no longer enchant it.
#[test]
fn pre_e2_simultaneous_auras_read_the_common_attachment_host() {
    let mut g = game(&[
        ("Song of the Dryads", 0, G),
        ("Mystic Subdual", 1, G),
        ("Grizzly Bears", 1, B),
    ]);
    assert_recoverable((&g).into());
    let host = object(&g, 2);
    let entries = [0, 1].map(|id| (object(&g, id), Some(host)));
    let batch = g.commit_chosen_aura_entries(&entries).unwrap();
    assert!(matches!(batch.group, EventGroup::Simultaneous { .. }));
    for occurrence in &batch.occurrences {
        assert!(matches!(
            occurrence.proposed,
            ProposedEvent::Move {
                destination: Zone::Battlefield,
                ..
            }
        ));
        assert_eq!(
            occurrence.actual.attachment.as_ref().unwrap().target,
            Some(AttachmentHost::Object(host))
        );
        assert!(
            occurrence
                .before
                .objects
                .iter()
                .any(|row| row.object == host)
        );
    }
    let rows = [0, 1].map(|id| g.current(object(&g, id)).unwrap());
    assert!(
        rows.iter()
            .all(|row| row.attached_to == Some(AttachmentHost::Object(host)))
    );
    assert_eq!(rows[0].attachment_timestamp, rows[1].attachment_timestamp);
    assert!(g.characteristics(host).unwrap().has_subtype("Forest"));
    g.stabilize().unwrap();
    Driver::request(&mut g, u64::MAX);
    assert_eq!(
        g.zone(object(&g, 1)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
}

/// CR 205.1b, 305.6: Urborg adds Swamp to every land, its own and the
/// opponent's, keeping their other land types and rules-text mana
/// abilities, and each taps for {B} too. No land becomes a creature.
#[test]
fn urborg_adds_swamp_to_each_land() {
    let mut g = game(&[
        ("Forest", 0, B),
        ("Breeding Pool", 0, B),
        ("Forest", 1, B),
        ("Urborg, Tomb of Yawgmoth", 0, H),
    ]);
    let (forest, pool, theirs) = (object(&g, 0), object(&g, 1), object(&g, 2));
    let urborg = object(&g, 3);
    Driver::action(&mut g, Action::PlayLand { object: urborg });
    settle(&mut g, &[]);
    let urborg = g.object_id(CardId(3)).unwrap();
    for (land, subtypes, mana) in [
        (forest, &["Forest", "Swamp"][..], &[Color::G, Color::B][..]),
        (theirs, &["Forest", "Swamp"], &[Color::G, Color::B]),
        (
            pool,
            &["Forest", "Island", "Swamp"],
            &[Color::G, Color::U, Color::B],
        ),
        (urborg, &["Swamp"], &[Color::B]),
    ] {
        let c = g.characteristics(land).unwrap();
        assert_eq!(c.subtypes, subtypes);
        assert!(!c.has_type(CardKind::Creature));
        assert_eq!(g.mana_abilities(land).unwrap(), mana);
    }
}

/// CR 305.7, 613.8a: Blood Moon removes Urborg's ability, so Urborg's
/// effect depends on Blood Moon's and never applies, whichever came
/// first: both board orders, and Urborg played after Blood Moon.
/// Nonbasic lands are Mountains and a basic Forest only taps for {G}.
#[test]
fn blood_moon_removes_urborg_whatever_the_timestamps() {
    const URBORG_NAME: &str = "Urborg, Tomb of Yawgmoth";
    for (first, second, played) in [
        (URBORG_NAME, "Blood Moon", B),
        ("Blood Moon", URBORG_NAME, B),
        ("Blood Moon", URBORG_NAME, H),
    ] {
        let mut g = game(&[
            ("Forest", 0, B),
            ("Breeding Pool", 0, B),
            ("Mountain", 0, B),
            (first, 0, B),
            (second, 0, played),
        ]);
        let urborg = if first == URBORG_NAME { 3 } else { 4 };
        let (forest, pool) = (object(&g, 0), object(&g, 1));
        if played == H {
            let object = object(&g, urborg);
            Driver::action(&mut g, Action::PlayLand { object });
            settle(&mut g, &[]);
        }
        let urborg = g.object_id(CardId(urborg)).unwrap();
        for land in [pool, urborg] {
            let c = g.characteristics(land).unwrap();
            assert_eq!(c.subtypes, ["Mountain"], "{first} then {second}");
            assert_eq!(g.mana_abilities(land).unwrap(), vec![Color::R]);
        }
        assert_eq!(g.characteristics(forest).unwrap().subtypes, ["Forest"]);
        assert_eq!(g.mana_abilities(forest).unwrap(), vec![Color::G]);
    }
}

/// CR 205.1b, 613.4b: Nature's Revolt makes each land a 2/2 creature that
/// keeps its land types and taps for mana (CR 302.6: the lands were under
/// control since the turn began); a later Giant Growth applies in 7c.
/// CR 613.8a: Song of the Dryads makes Keiga a land, which changes what
/// the earlier Nature's Revolt applies to, so Revolt waits for it; by CR
/// 613.6 the 7b set is the layer-4 set, so Keiga is a 2/2 too.
#[test]
fn natures_revolt_animates_lands_after_song_of_the_dryads() {
    let mut g = game(&[
        ("Nature's Revolt", 0, H),
        ("Song of the Dryads", 0, H),
        ("Giant Growth", 0, H),
        ("Keiga, the Tide Star", 1, B),
        ("Forest", 1, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let (keiga, theirs, forest) = (object(&g, 3), object(&g, 4), object(&g, 5));
    cast_on(&mut g, 0, &[], &[5, 6, 7, 8, 9]);
    for land in [forest, theirs] {
        let c = g.characteristics(land).unwrap();
        assert!(c.has_type(CardKind::Land) && c.has_type(CardKind::Creature));
        assert_eq!(c.subtypes, ["Forest"]);
        assert_eq!(pt(&g, land), (q(2), q(2)));
    }
    assert_eq!(pt(&g, keiga), (q(5), q(5)), "Keiga is not a land yet");
    cast_on(&mut g, 1, &[keiga], &[10, 11, 12]);
    let c = g.characteristics(keiga).unwrap();
    assert!(c.has_type(CardKind::Land) && c.has_type(CardKind::Creature));
    assert_eq!(c.subtypes, ["Forest"]);
    assert!(c.colors.is_empty());
    assert_eq!(pt(&g, keiga), (q(2), q(2)));
    assert_eq!(g.mana_abilities(keiga).unwrap(), vec![Color::G]);
    cast_on(&mut g, 2, &[forest], &[13]);
    assert_eq!(pt(&g, forest), (q(5), q(5)));
}

/// The land grants lower exactly; each forged shape outside the admitted
/// rows is rejected. CR 205.1b, 208.3, 305.6, 613.6.
#[test]
fn land_type_grants_lower_exactly_and_forged_shapes_reject() {
    use mtg_contracts::kir::{Atom, Pred, SubtypeFamily, SubtypeOp};
    type Edit<'a> = &'a dyn Fn(&mut Scope, &mut Vec<Change>);
    let lands = Scope::matching(Pred(vec![Atom::Type {
        kind: CardKind::Land,
    }]));
    let edited = |d: &Definition, edit: Edit| {
        let mut d = d.clone();
        let StaticEffect::Continuous {
            affects, changes, ..
        } = &mut d.static_abilities[0].effect
        else {
            unreachable!()
        };
        edit(affects, changes);
        d.validate()
    };
    let urborg = lowered(URBORG);
    let StaticEffect::Continuous {
        affects, changes, ..
    } = &urborg.static_abilities[0].effect
    else {
        panic!("Urborg is one continuous static")
    };
    assert_eq!(affects, &lands);
    assert_eq!(
        changes,
        &[Change::Subtypes {
            op: SubtypeOp::Add,
            family: SubtypeFamily::Land,
            subtypes: vec!["Swamp".into()],
        }]
    );
    let revolt = lowered(NATURES_REVOLT);
    let StaticEffect::Continuous {
        affects, changes, ..
    } = &revolt.static_abilities[0].effect
    else {
        panic!("Nature's Revolt is one continuous static")
    };
    assert_eq!(affects, &lands);
    assert!(matches!(
        changes.as_slice(),
        [
            Change::AddTypes { kinds },
            Change::SetPowerToughness {
                power: Some(p),
                toughness: Some(t),
            },
        ] if kinds == &[CardKind::Creature]
            && p.as_fixed() == Some(&q(2))
            && t.as_fixed() == Some(&q(2))
    ));
    let change = "cell:static:continuous-change";
    let creatures = |scope: &mut Scope, _: &mut Vec<Change>| {
        *scope = Scope::matching(Pred(vec![Atom::Type {
            kind: CardKind::Creature,
        }]));
    };
    let subtypes = |list: &'static [&'static str]| {
        move |_: &mut Scope, changes: &mut Vec<Change>| {
            let [Change::Subtypes { subtypes, .. }] = changes.as_mut_slice() else {
                unreachable!()
            };
            *subtypes = list.iter().map(|s| s.to_string()).collect();
        }
    };
    for edit in [
        // Land subtypes only on lands, and only land subtypes.
        &creatures as Edit,
        &subtypes(&["Elf"]),
        &subtypes(&[]),
        &subtypes(&["Swamp", "Swamp"]),
    ] {
        assert_eq!(edited(&urborg, edit).unwrap_err(), change);
    }
    for edit in [
        // A static animation sets both base P/T in the same effect, and
        // a base P/T needs creatures or that animation.
        &(|_: &mut Scope, c: &mut Vec<Change>| {
            c.pop();
        }) as Edit,
        &|_: &mut Scope, c: &mut Vec<Change>| {
            c.remove(0);
        },
    ] {
        assert_eq!(edited(&revolt, edit).unwrap_err(), change);
    }
    // CR 613.8: a layer-4 scope reads types only; a color is layer 5.
    let colored = |scope: &mut Scope, _: &mut Vec<Change>| {
        let Scope::Matching { filter, .. } = scope else {
            unreachable!()
        };
        filter.0.push(Atom::Color { color: Color::G });
    };
    assert_eq!(
        edited(&revolt, &colored).unwrap_err(),
        "cell:static:continuous-scope"
    );
    assert!(edited(&revolt, &|_, _| {}).is_ok());
}

/// CR 205.1b, 208.3, 613.4b: Ensoul Artifact makes the enchanted artifact
/// a creature in addition to its other types, with base P/T 5/5. The
/// Equipment keeps its card type and subtype.
#[test]
fn ensoul_artifact_animates_the_enchanted_artifact() {
    let mut g = game(&[
        ("Ensoul Artifact", 0, H),
        ("Colossus Hammer", 0, B),
        ("Island", 0, B),
        ("Island", 0, B),
    ]);
    let hammer = object(&g, 1);
    assert!(
        !g.characteristics(hammer)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    cast_on(&mut g, 0, &[hammer], &[2, 3]);
    let c = g.characteristics(hammer).unwrap();
    assert!(c.has_type(CardKind::Artifact) && c.has_type(CardKind::Creature));
    assert_eq!(c.subtypes, ["Equipment"]);
    assert_eq!(pt(&g, hammer), (q(5), q(5)));
}

/// CR 702.6a: Equip can target its animated source. The attachment itself
/// does nothing under CR 301.5c and 701.3b.
#[test]
fn equip_can_target_its_animated_source() {
    let mut g = game(&[
        ("Ensoul Artifact", 0, H),
        ("Lightning Greaves", 0, B),
        ("Island", 0, B),
        ("Island", 0, B),
    ]);
    let greaves = object(&g, 1);
    cast_on(&mut g, 0, &[greaves], &[2, 3]);
    assert!(
        g.characteristics(greaves)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: greaves,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    let targets = Driver::request(&mut g, u64::MAX);
    assert_eq!(targets.objects_offered(), vec![greaves]);
    Driver::pick_object(&mut g, greaves);
    settle(&mut g, &[]);
    assert_eq!(g.current(greaves).unwrap().attached_to, None);
}

/// CR 601.2c, 608.2b: the permanent filter uses the Vehicle's live types
/// both when announced and after the animating Aura leaves.
#[test]
fn creature_target_becomes_illegal_when_the_vehicle_stops_being_a_creature() {
    let mut cards = vec![
        ("Ensoul Artifact", 0, H),
        ("Skybox Ferry", 0, B),
        ("Unsummon", 0, H),
        ("Regress", 0, H),
    ];
    cards.extend([("Island", 0, B); 6]);
    let mut g = game(&cards);
    let ferry = object(&g, 1);
    assert!(
        !g.characteristics(ferry)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    cast_on(&mut g, 0, &[ferry], &[4, 5]);
    assert!(
        g.characteristics(ferry)
            .unwrap()
            .has_type(CardKind::Creature)
    );

    Driver::cast(&mut g, CardId(2));
    Driver::pick_object(&mut g, ferry);
    Driver::pay(&mut g, &[6]);
    assert_eq!(g.state.rules.stack.len(), 1);
    let aura = object(&g, 0);
    cast_on(&mut g, 3, &[aura], &[7, 8, 9]);
    assert_eq!(g.zone(ferry), Some(Zone::Battlefield));
    assert!(
        !g.characteristics(ferry)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    assert_eq!(
        g.zone(object(&g, 2)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
}

/// CR 613.8a: Yavimaya makes every land a Forest, which changes what
/// Living Lands applies to, so Living Lands waits for it whichever came
/// first. Every land, either player's, is a 1/1 Forest creature that
/// keeps its other land types and mana.
#[test]
fn living_lands_waits_for_yavimaya_whatever_the_timestamps() {
    const LIVING: &str = "Living Lands";
    const YAVIMAYA_NAME: &str = "Yavimaya, Cradle of Growth";
    for (first, second) in [(LIVING, YAVIMAYA_NAME), (YAVIMAYA_NAME, LIVING)] {
        let g = game(&[
            ("Mountain", 0, B),
            ("Island", 1, B),
            (first, 0, B),
            (second, 0, B),
        ]);
        let yavimaya = object(&g, if first == YAVIMAYA_NAME { 2 } else { 3 });
        for (land, subtypes, mana) in [
            (
                object(&g, 0),
                &["Mountain", "Forest"][..],
                &[Color::R, Color::G][..],
            ),
            (object(&g, 1), &["Island", "Forest"], &[Color::U, Color::G]),
            (yavimaya, &["Forest"], &[Color::G]),
        ] {
            let c = g.characteristics(land).unwrap();
            assert!(
                c.has_type(CardKind::Land) && c.has_type(CardKind::Creature),
                "{first} then {second}"
            );
            assert_eq!(c.subtypes, subtypes);
            assert_eq!(pt(&g, land), (q(1), q(1)));
            assert_eq!(g.mana_abilities(land).unwrap(), mana);
        }
    }
}

/// CR 613.4b, 613.7: two Auras each set the enchanted artifact's base P/T
/// in 7b, and the later timestamp wins; a +1/+1 counter applies on top
/// (CR 613.4c).
#[test]
fn two_base_setters_on_one_artifact_follow_timestamps() {
    // Ensoul Artifact costs {1}{U}; Mightstone's Animation {3}{U}.
    let cost = |card: u32| if card == 0 { 2 } else { 4 };
    for (first, second, base) in [(0, 1, 4), (1, 0, 5)] {
        let mut cards = vec![
            ("Ensoul Artifact", 0, H),
            ("Mightstone's Animation", 0, H),
            ("Colossus Hammer", 0, B),
        ];
        cards.extend([("Island", 0, B); 6]);
        let mut g = game(&cards);
        let hammer = object(&g, 2);
        let lands: Vec<u32> = (3..9).collect();
        let (paid_first, paid_second) = lands.split_at(cost(first));
        cast_on(&mut g, first, &[hammer], paid_first);
        cast_on(&mut g, second, &[hammer], paid_second);
        for aura in [first, second] {
            let aura = object(&g, aura);
            assert_eq!(
                g.current(aura).unwrap().attached_to,
                Some(AttachmentHost::Object(hammer))
            );
        }
        assert_eq!(
            pt(&g, hammer),
            (q(base), q(base)),
            "base from card {second}"
        );
        // The counter is placed directly; no witness card here adds one.
        g.state
            .rules
            .objects
            .get_mut(&hammer.card)
            .unwrap()
            .plus_one_counters = 1.into();
        assert_eq!(pt(&g, hammer), (q(base + 1), q(base + 1)));
    }
}

/// CR 115.1, 601.2c: with only a non-animating land static in play (and
/// animating statics only in the catalog), a land is not a creature, so
/// Giant Growth offers only the creature.
#[test]
fn giant_growth_cannot_target_an_unanimated_land() {
    let mut g = game(&[
        ("Giant Growth", 0, H),
        ("Llanowar Elves", 0, B),
        ("Forest", 0, B),
        ("Urborg, Tomb of Yawgmoth", 0, B),
    ]);
    let elves = object(&g, 1);
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }));
    let offered: Vec<_> = d
        .candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Object { object } => Some(*object),
            _ => None,
        })
        .collect();
    assert_eq!(offered, [elves]);
}

const MIRE_KAVU: &str = record!("0bc58096-7925-4870-bb95-58cce51ea8e7");

/// COR-10: "Synthetic Colorless Land Aura" is a test definition: Song of the
/// Dryads' frozen record without the Forest subtype, so the permanent it
/// enchants becomes a colorless land and keeps its abilities (CR 305.7
/// strips them only with a land type). No card on the pinned cut makes a
/// creature a noncreature and leaves its abilities. Mire Kavu then still
/// has its "gets +1/+1" static, which applies only while it is a creature
/// (CR 208.3, 613.4c): it has no power or toughness.
#[test]
fn cor10_a_pt_static_on_a_noncreature_applies_to_nothing() {
    let mut g = {
        let mut started = unstarted_with(
            &[
                ("Mire Kavu", 0, B),
                ("Swamp", 0, B),
                ("Synthetic Colorless Land Aura", 0, H),
                ("Forest", 0, B),
                ("Forest", 0, B),
                ("Forest", 0, B),
            ],
            |catalog| {
                let mut aura = lowered(SONG_OF_THE_DRYADS);
                aura.oracle_id = "6c1d2e3f-4a5b-4c6d-8e7f-0a1b2c3d4e5f".into();
                aura.name = "Synthetic Colorless Land Aura".into();
                let StaticEffect::Continuous { changes, .. } = &mut aura.static_abilities[0].effect
                else {
                    panic!("Song of the Dryads changed shape");
                };
                changes.retain(|change| !matches!(change, Change::Subtypes { .. }));
                aura.capabilities = aura.requirements();
                aura.validate().unwrap();
                definition_tiers(&aura).unwrap();
                catalog.definitions.push(aura);
                catalog.definitions.push(lowered(MIRE_KAVU));
                catalog
                    .definitions
                    .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
            },
        );
        Driver::request(&mut started, u64::MAX);
        started
    };
    let kavu = object(&g, 0);
    assert_eq!(pt(&g, kavu), (q(4), q(3)));
    cast_on(&mut g, 2, &[kavu], &[3, 4, 5]);
    let c = g.characteristics(kavu).unwrap();
    assert_eq!(c.kind, CardKind::Land);
    assert!(c.subtypes.is_empty() && c.power.is_none() && c.toughness.is_none());
    checked(&g);
}

/// Tap land `id` for `color` at priority, answering its colour choice.
fn float(g: &mut Game, id: u32, color: Color) {
    let object = object(g, id);
    Driver::action(g, Action::ActivateMana { object });
    let d = Driver::request(g, u64::MAX);
    assert_eq!(
        d.reason,
        Reason::ManaColor {
            source: Some(object)
        }
    );
    let answer = d.pick_one(&Candidate::Color { color }).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

const BASIC_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
const FIVE: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

/// CR 205.1b, 305.6-7: Prismatic Omen makes each land its controller
/// controls every basic land type in addition to its other types: a
/// nonbasic land keeps its printed {C} ability and taps for each colour,
/// and that mana pays a spell. An opponent's land is unchanged. A land
/// that enters later has the types at once (CR 613.7, 611.3a), and all
/// lose them when the Omen leaves.
#[test]
fn prismatic_omen_makes_your_lands_every_basic_land_type() {
    let mut g = game(&[
        ("Rogue's Passage", 0, B),
        ("Forest", 1, B),
        ("Prismatic Omen", 0, H),
        ("Command Tower", 0, H),
        ("Regress", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let (passage, theirs) = (object(&g, 0), object(&g, 1));
    assert_eq!(g.mana_abilities(passage).unwrap(), vec![Color::C]);
    cast_on(&mut g, 2, &[], &[5, 6]);
    let omen = object(&g, 2);
    let with_own = [&FIVE[..], &[Color::C]].concat();
    let c = g.characteristics(passage).unwrap();
    assert_eq!(c.subtypes, BASIC_TYPES);
    assert!(!c.has_type(CardKind::Creature));
    assert_eq!(g.mana_abilities(passage).unwrap(), with_own);
    assert_eq!(g.characteristics(theirs).unwrap().subtypes, ["Forest"]);
    assert_eq!(g.mana_abilities(theirs).unwrap(), vec![Color::G]);
    let tower = object(&g, 3);
    Driver::action(&mut g, Action::PlayLand { object: tower });
    settle(&mut g, &[]);
    let tower = g.object_id(CardId(3)).unwrap();
    assert_eq!(g.characteristics(tower).unwrap().subtypes, BASIC_TYPES);
    // The Forests pay {U} only through the added Island type.
    for (land, color) in [(7, Color::U), (8, Color::G), (9, Color::G)] {
        float(&mut g, land, color);
    }
    cast_on(&mut g, 4, &[omen], &[]);
    assert_eq!(
        g.zone(object(&g, 2)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    for land in [passage, tower] {
        assert!(g.characteristics(land).unwrap().subtypes.is_empty());
    }
    assert_eq!(g.mana_abilities(passage).unwrap(), vec![Color::C]);
    assert_eq!(
        g.characteristics(object(&g, 5)).unwrap().subtypes,
        ["Forest"]
    );
    checked(&g);
}

/// CR 613.7, 613.8a: neither Blood Moon nor Prismatic Omen changes what
/// the other applies to or does, so the later one decides a nonbasic
/// land's types. Omen later: the land is a Mountain and every basic land
/// type, with only their mana abilities (CR 305.7: Blood Moon removed its
/// printed {C}). Blood Moon later: it is a Mountain only. A basic land is
/// every basic land type either way.
#[test]
fn blood_moon_and_prismatic_omen_follow_timestamps() {
    for (first, second) in [
        ("Blood Moon", "Prismatic Omen"),
        ("Prismatic Omen", "Blood Moon"),
    ] {
        let g = game(&[
            ("Rogue's Passage", 0, B),
            ("Forest", 0, B),
            (first, 0, B),
            (second, 0, B),
        ]);
        let (passage, forest) = (object(&g, 0), object(&g, 1));
        let subtypes = |land| g.characteristics(land).unwrap().subtypes;
        let mana = |land| g.mana_abilities(land).unwrap();
        use Color::{B as Bk, G as Gr, R, U, W};
        if second == "Prismatic Omen" {
            assert_eq!(
                subtypes(passage),
                ["Mountain", "Plains", "Island", "Swamp", "Forest"]
            );
            assert_eq!(mana(passage), [R, W, U, Bk, Gr]);
        } else {
            assert_eq!(subtypes(passage), ["Mountain"]);
            assert_eq!(mana(passage), [R]);
        }
        assert_eq!(
            subtypes(forest),
            ["Forest", "Plains", "Island", "Swamp", "Mountain"],
            "{first} then {second}"
        );
        assert_eq!(mana(forest), [Gr, W, U, Bk, R]);
        checked(&g);
    }
}

/// CR 303.4, 305.6: Nylea's Presence makes only the land it enchants,
/// here an opponent's, every basic land type; it keeps its printed {C}.
#[test]
fn nyleas_presence_makes_the_enchanted_land_every_basic_land_type() {
    let mut g = game(&[
        ("Rogue's Passage", 1, B),
        ("Nylea's Presence", 0, H),
        ("Forest", 0, B),
        ("Forest", 0, B),
    ]);
    let (theirs, forest) = (object(&g, 0), object(&g, 2));
    cast_on(&mut g, 1, &[theirs], &[2, 3]);
    let c = g.characteristics(theirs).unwrap();
    assert_eq!(c.subtypes, BASIC_TYPES);
    assert_eq!(
        g.mana_abilities(theirs).unwrap(),
        [&FIVE[..], &[Color::C]].concat()
    );
    assert_eq!(g.characteristics(forest).unwrap().subtypes, ["Forest"]);
    assert_eq!(g.mana_abilities(forest).unwrap(), vec![Color::G]);
}

/// CR 305.6: "every basic land type in addition to its other types" lowers
/// as the five basic land types, for lands you control and for an
/// enchanted land (the compiler's own test refuses every other form).
/// Their continuous static keeps them out of the search tier, as Urborg.
/// Leyline of the Guildpact lowers whole, with its opening-hand action
/// (CR 103.6a).
#[test]
fn every_basic_land_type_lowers_as_the_five_basic_land_types() {
    use mtg_contracts::kir::{ExecutionTier, SubtypeFamily, SubtypeOp};
    let added = [Change::Subtypes {
        op: SubtypeOp::Add,
        family: SubtypeFamily::Land,
        subtypes: BASIC_TYPES.map(String::from).to_vec(),
    }];
    for raw in [
        PRISMATIC_OMEN,
        DRYAD_OF_THE_ILYSIAN_GROVE,
        NYLEAS_PRESENCE,
        LEYLINE_OF_THE_GUILDPACT,
    ] {
        let d = lowered(raw);
        let found = d.static_abilities.iter().any(
            |a| matches!(&a.effect, StaticEffect::Continuous { changes, .. } if changes == &added),
        );
        assert!(found, "{}: {:#?}", d.name, d.static_abilities);
        let tiers = definition_tiers(&d).unwrap();
        assert!(!tiers.admits(ExecutionTier::Search), "{}", d.name);
    }
    assert_eq!(
        lowered(LEYLINE_OF_THE_GUILDPACT).opening_hand_action,
        Some(mtg_contracts::OpeningHandAction::BeginOnBattlefield)
    );
}
