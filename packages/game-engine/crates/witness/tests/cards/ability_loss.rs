//! Static ability loss, type replacement, land type grants, dependencies, and APNAP timestamps.
//! CR 113.10, 205.1a-b, 205.3d, 205.4b, 302.6, 305.6-7, 604.3a, 613.1d/f, 613.4a-b, 613.6-8, 614.12, 700.5.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

const KENRITHS_TRANSFORMATION: &str = record!("a492a323-df8a-40fd-bff0-50091baa7700");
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
const NIBLIS_OF_DUSK: &str = record!("d14d41a5-6f38-43c7-b95c-b4a723002c20");
const TRUE_CONVICTION: &str = record!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7");
const REGRESS: &str = record!("2fa763ad-4d94-4c3a-a099-13ac22c09ce4");
const DARU_WARCHIEF: &str = record!("3fce53fb-6914-4f43-b46b-18ca32ab21b2");
const BLAZING_ARCHON: &str = record!("82a70e4c-01ed-4280-80e4-86cb2bf6e63d");
const URBORG: &str = record!("db6174d7-211d-4817-b8e4-8384594c83f9");
const LIVING_LANDS: &str = record!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d");
const YAVIMAYA: &str = record!("8dd5f5af-d2d8-4356-8617-8381081b930c");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const PRISMATIC_OMEN: &str = record!("d90882ae-6572-4214-8d9c-0bdfb75f9be2");
const ROGUES_PASSAGE: &str = record!("f29dc596-2121-4421-8463-15f6c2e8b9b3");

/// CR 108.4a, 113.6b, 302.6, 605.3a: live grants from an owner's graveyard.
#[test]
fn graveyard_grants() {
    const ANGER: &str = record!("eaabd151-2160-4bff-82c0-3fa88659be98");
    const PORTAL: &str = record!("8d7e05ba-5406-4d5e-bb8f-a4a6f3b0eaa7");
    run_cases(&[
        (
            "a stolen Anger dies, then a Mountain enables its owner's new creatures",
            &[ANGER, LLANOWAR_ELVES],
            "any; 0>1B Anger; 1B Grizzly Bears; 0H Murder; 0H Llanowar Elves*2; 0B Swamp*3; 0B Forest*2; 0H Mountain",
            "play 2 t=0 pay=5..=7; play 3 pay=8; chk can_mana 3=n; land 10; settle; play 4 pay=9; mana 3; atk 4->1; req",
            "zone 0=G0; no_kw 1=Haste; tap 3=y; tap 4=y",
        ),
        (
            "the land uses its Portal grant to cover a green cost",
            &[PORTAL, LLANOWAR_ELVES],
            "any; 0B Riftstone Portal; 0G Riftstone Portal; 1B Island; 0H Llanowar Elves",
            "chk mana_abils 0=C,G,W; chk mana_abils 2=U; cast 3; mana 0; pick 1; col G; finish; settle",
            "tap 0=y; zone 3=B; mana 0=-",
        ),
    ]);
}

/// Core layer-4/6/7 ability loss, CDA removal, Humility, Archetype, and Blood Moon dependencies.
#[test]
fn ability_loss_layers_dependencies_and_land_types() {
    run_cases(&[
        (
            "grant before loss loses flying, counter still adds over 3/3 Elk",
            &[KENRITHS_TRANSFORMATION, LIGHTFOOT_TECHNIQUE],
            "any; 0B Grizzly Bears; 0H Kenrith's Transformation; 0H Lightfoot Technique; 0B Forest*2; 0B Plains*2; libs Forest*6",
            "play 2 t=0 pay=5,6 check; play 1 t=0 pay=3,4 check",
            "kw 0=-; pt 0=4/4",
        ),
        (
            "lord loses anthem and islandwalk; follower keeps own ability",
            &[LORD_OF_ATLANTIS, KIORAS_FOLLOWER, MYSTIC_SUBDUAL],
            "any; 0B Lord of Atlantis; 0B Kiora's Follower; 0H Mystic Subdual; 0B Island*2; libs Forest*6",
            "play 2 t=0 pay=3,4 check",
            "pt 1=2/2; kw 1=-; pt 0=0/2; can_act 1=y",
        ),
        (
            "activated and mana abilities stop after Kenrith's Transformation",
            &[KIORAS_FOLLOWER, LLANOWAR_ELVES, KENRITHS_TRANSFORMATION],
            "any; 0B Kiora's Follower; 0B Llanowar Elves; 0H Kenrith's Transformation*2; 0B Forest*4; libs Forest*6",
            "play 2 t=0 pay=4,5 check; play 3 t=1 pay=6,7 check",
            "can_act 0=n; can_mana 1=n; mana_abils 1=-",
        ),
        (
            "lost CDA reverts Tarmogoyf to printed 0/1 (-2/1 with Mystic Subdual)",
            &[TARMOGOYF, MYSTIC_SUBDUAL, LIGHTFOOT_TECHNIQUE],
            "any; 0B Tarmogoyf; 0H Mystic Subdual; 0B Island*2; 0G Grizzly Bears; 0G Forest; 0G Lightfoot Technique; libs Forest*6",
            "play 1 t=0 pay=2,3 check",
            "pt 0=-2/1",
        ),
        (
            "Blood Moon makes nonbasics Mountains without entry replacements; basics unchanged",
            &[
                COMMAND_TOWER,
                BREEDING_POOL,
                BLOOD_MOON,
                CRUMBLING_NECROPOLIS,
            ],
            "any; 0B Command Tower; 0B Breeding Pool; 0B Forest; 0B Mountain*2; 0H Blood Moon; 0H Crumbling Necropolis; libs Forest*6",
            "play 5 pay=2,3,4 check; land 6; settle",
            "subtypes 0=Mountain; mana_abils 0=R; subtypes 1=Mountain; mana_abils 1=R; mana_abils 2=G; zone 6=B; tap 6=n; mana_abils 6=R",
        ),
        (
            "Blood Moon depends on Song of the Dryads on creatures; independent on nonbasic lands",
            &[KEIGA, COMMAND_TOWER, BLOOD_MOON, SONG_OF_THE_DRYADS],
            "any; 1B Keiga, the Tide Star; 1B Command Tower; 0B Blood Moon; 0H Song of the Dryads*2; 0B Forest*6; libs Forest*6",
            "play 3 t=0 pay=5,6,7 check; play 4 t=1 pay=8,9,10 check",
            "kind 0=Land; no_pt 0=y; subtypes 0=Mountain; col 0=-; kw 0=-; mana_abils 0=R; subtypes 1=Forest; mana_abils 1=G",
        ),
        (
            "Humility makes all creatures 1/1 abilityless; later Lightfoot Technique grants flying",
            &[
                LORD_OF_ATLANTIS,
                KIORAS_FOLLOWER,
                KEIGA,
                TARMOGOYF,
                HUMILITY,
                LIGHTFOOT_TECHNIQUE,
            ],
            "any; 0B Lord of Atlantis; 0B Kiora's Follower; 0B Keiga, the Tide Star; 0B Tarmogoyf; 0H Humility; 0H Lightfoot Technique; 0B Plains*6; libs Forest*6",
            "play 4 pay=6,7,8,9 check; play 5 t=2 pay=10,11 check",
            "pt 0=1/1; kw 0=-; pt 1=1/1; kw 1=-; pt 3=1/1; kw 3=-; has_kw 2=flying; pt 2=2/2",
        ),
        (
            "Archetype forbids later flying grant while indestructible still applies",
            &[ARCHETYPE_OF_IMAGINATION, KEIGA, LIGHTFOOT_TECHNIQUE],
            "any; 0B Archetype of Imagination; 0B Grizzly Bears; 1B Keiga, the Tide Star; 0H Lightfoot Technique; 0B Plains*2; libs Forest*6",
            "play 3 t=2 pay=4,5 check",
            "has_kw 1=flying; no_kw 2=flying; has_kw 2=indestructible",
        ),
        (
            "Stormtide’s Island survives in the sacrificed Throne’s last known appearance",
            &[
                record!(witness_only "131a7475-0b9e-46eb-9ade-fef1b9820184"),
                record!("9684447a-5955-4bc7-8ad0-8bb8b316873b"),
            ],
            "any; 0B Throne of the High City; 1B Stormtide Leviathan; 0B Island*4",
            "chk subtypes 0=Island; use 0 pay=2..=5 prio; recover; settle",
            "zone 0=G0; monarch=0",
        ),
        (
            "Urborg adds Swamp and {B} to every land without animating them",
            &[BREEDING_POOL, URBORG, BLOOD_MOON],
            "any; 0B Forest; 0B Breeding Pool; 1B Forest; 0H Urborg, Tomb of Yawgmoth; libs Forest*6",
            "land 3; settle",
            "subtypes 0=Forest,Swamp; mana_abils 0=G,B; subtypes 2=Forest,Swamp; mana_abils 2=G,B; subtypes 1=Forest,Island,Swamp; mana_abils 1=G,U,B; subtypes 3=Swamp; mana_abils 3=B",
        ),
        (
            "Living Lands depends on Yavimaya (Living Lands first)",
            &[LIVING_LANDS, YAVIMAYA],
            "any; 0B Mountain; 1B Island; 0B Living Lands; 0B Yavimaya, Cradle of Growth; libs Forest*6",
            "",
            "has_type 0=Creature; subtypes 0=Mountain,Forest; pt 0=1/1; mana_abils 0=R,G; has_type 1=Creature; subtypes 1=Island,Forest; pt 1=1/1; mana_abils 1=U,G; subtypes 3=Forest; pt 3=1/1; mana_abils 3=G",
        ),
        (
            "Living Lands depends on Yavimaya (Yavimaya first)",
            &[LIVING_LANDS, YAVIMAYA],
            "any; 0B Mountain; 1B Island; 0B Yavimaya, Cradle of Growth; 0B Living Lands; libs Forest*6",
            "",
            "has_type 0=Creature; subtypes 0=Mountain,Forest; pt 0=1/1; mana_abils 0=R,G; has_type 1=Creature; subtypes 1=Island,Forest; pt 1=1/1; mana_abils 1=U,G; subtypes 2=Forest; pt 2=1/1; mana_abils 2=G",
        ),
    ]);
}

/// Later grant beats earlier loss, keeping legendary supertype and Elk base stats; prowess stops
/// after Mystic Subdual.
#[test]
fn kenrith_supertype_and_lost_triggered_prowess() {
    let mut g = setup(
        &[KEIGA, KENRITHS_TRANSFORMATION, LIGHTFOOT_TECHNIQUE],
        "any; 0B Keiga, the Tide Star; 0H Kenrith's Transformation; 0H Lightfoot Technique; 0B Forest*2; 0B Plains*2; libs Forest*6",
    );
    check(&g, "has_kw 0=flying");
    exec(&mut g, "play 1 t=0 pay=3,4 check");
    let c = g.characteristics(g.obj(0)).unwrap();
    assert!(c.legendary && c.kind == CardKind::Creature && c.additional_types.is_empty());
    check(&g, "subtypes 0=Elk; col 0=G; pt 0=3/3; kw 0=-");
    exec(&mut g, "play 2 t=0 pay=5,6 check");
    check(&g, "has_kw 0=flying; has_kw 0=indestructible; pt 0=4/4");

    // Prowess triggers on Mystic Subdual cast (+1/+1 and -2/-0 = 1/2), then stops triggering.
    let mut g = setup(
        &[NIBLIS_OF_DUSK, MYSTIC_SUBDUAL, LIGHTFOOT_TECHNIQUE],
        "any; 0B Niblis of Dusk; 0B Grizzly Bears; 0H Mystic Subdual; 0H Lightfoot Technique; 0B Island*2; 0B Plains*2; libs Forest*6",
    );
    exec(&mut g, "play 2 t=0 pay=4,5 check");
    check(&g, "kw 0=-; pt 0=1/2");
    exec(&mut g, "cast 3; t 1; pay 6,7");
    assert!(g.state.rules.pending_triggers.is_empty());
    check(&g, "stack=1");
    exec(&mut g, "settle");
    check(&g, "pt 0=1/2");
}

/// CR 700.5, 205.1a: Heliod devotion threshold toggles Creature + God types while keeping vigilance.
#[test]
fn heliod_devotion_and_prismatic_omen() {
    let g = run(
        &[HELIOD, DARU_WARCHIEF],
        "any; 0B Heliod, God of the Sun; 0B Daru Warchief; libs Forest*6",
        "",
        "has_kw 1=vigilance; subtypes 0=-",
    );
    let c = g.characteristics(g.obj(0)).unwrap();
    assert_eq!(
        (c.kind, c.additional_types, c.legendary, c.power),
        (CardKind::Enchantment, vec![], true, None)
    );
    let g = run(
        &[HELIOD, DARU_WARCHIEF, BLAZING_ARCHON],
        "any; 0B Heliod, God of the Sun; 0B Daru Warchief; 0B Blazing Archon; libs Forest*6",
        "",
        "has_type 0=Creature; subtypes 0=God; pt 0=5/6",
    );
    let _ = g;

    // Prismatic Omen: own lands get all 5 basic types + colors (keeping {C}), opponent unchanged,
    // later land gains them, floating mana pays Regress, bouncing removes added types.
    let mut g = setup(
        &[
            ROGUES_PASSAGE,
            PRISMATIC_OMEN,
            COMMAND_TOWER,
            REGRESS,
            BLOOD_MOON,
        ],
        "any; 0B Rogue's Passage; 1B Forest; 0H Prismatic Omen; 0H Command Tower; 0H Regress; 0B Forest*5; libs Forest*6",
    );
    check(&g, "mana_abils 0=C");
    exec(&mut g, "play 2 pay=5,6 check; land 3; settle");
    check(
        &g,
        "subtypes 0=Plains,Island,Swamp,Mountain,Forest; mana_abils 0=W,U,B,R,G,C; \
         subtypes 1=Forest; mana_abils 1=G; subtypes 3=Plains,Island,Swamp,Mountain,Forest",
    );
    exec(
        &mut g,
        "mana 7; col U; mana 8; col G; mana 9; col G; play 4 t=2 pay=- check",
    );
    check(
        &g,
        "zone 2=H0; subtypes 0=-; subtypes 3=-; mana_abils 0=C; subtypes 5=Forest",
    );
}

/// CR 613.6, 613.7m: layer-4 static outlasts Turn to Frog on its source; simultaneous timestamps
/// follow APNAP or fault on same-controller ambiguity.
#[test]
fn layer4_static_survival_and_simultaneous_timestamps() {
    // Graft Living Lands static onto Toxicrene so Turn to Frog can target it.
    let statics = mtg_witness::lower(LIVING_LANDS).static_abilities;
    let toxicrene = mtg_witness::lower(TOXICRENE).oracle_id;
    let mut catalog = mtg_witness::catalog(&[TOXICRENE, TURN_TO_FROG]);
    let d = catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == toxicrene)
        .unwrap();
    d.static_abilities = statics;
    d.source_labels.as_mut().unwrap().clauses.clear();
    d.capabilities = d.requirements();
    catalog.validate().unwrap();
    let mut g = Board::from_catalog(catalog, "ability-loss-witness")
        .battlefield(0, "Toxicrene")
        .battlefield(0, "Forest")
        .hand(0, "Turn to Frog")
        .battlefield_n(0, "Island", 2)
        .libraries("Forest", 6)
        .start();
    check(&g, "has_type 1=Creature; pt 1=1/1");
    exec(&mut g, "play 2 t=0 pay=3,4 check");
    check(&g, "has_type 1=Creature; pt 1=1/1");
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    check(&restored, "has_type 1=Creature; pt 1=1/1");

    // Layer-6 static on a creature loses its grant to other creatures under Turn to Frog, then restores at cleanup.
    let mut catalog = mtg_witness::catalog(&[TOXICRENE, TURN_TO_FROG]);
    let d = catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == toxicrene)
        .unwrap();
    d.static_abilities = mtg_witness::lower(TRUE_CONVICTION).static_abilities;
    d.source_labels.as_mut().unwrap().clauses.clear();
    d.capabilities = d.requirements();
    catalog.validate().unwrap();
    let mut g = Board::from_catalog(catalog, "ability-loss-grantor")
        .battlefield(0, "Toxicrene")
        .battlefield(0, "Grizzly Bears")
        .hand(0, "Turn to Frog")
        .battlefield_n(0, "Island", 2)
        .libraries("Forest", 6)
        .start();
    check(&g, "has_kw 1=double strike; has_kw 1=lifelink");
    exec(&mut g, "play 2 t=0 pay=3,4 check; chk kw 1=-");
    exec(&mut g, "next_turn");
    check(&g, "has_kw 1=double strike; has_kw 1=lifelink");

    // APNAP simultaneous timestamps: active True Conviction < opponent Humility -> loses keywords;
    // active Humility < opponent True Conviction -> keeps keywords.
    run_cases(&[
        (
            "active True Conviction loses to opponent Humility",
            &[TRUE_CONVICTION, KEIGA, HUMILITY],
            "any; 0B True Conviction; 0B Keiga, the Tide Star; 1B Humility; libs Forest*6",
            "",
            "kw 1=-; kw_changes 1=-/flying",
        ),
        (
            "active Humility yields to opponent True Conviction",
            &[TRUE_CONVICTION, HUMILITY],
            "any; 0B Humility; 1B True Conviction; 1B Grizzly Bears; libs Forest*6",
            "",
            "has_kw 2=double strike; has_kw 2=lifelink; pt 2=1/1",
        ),
    ]);

    // Same-controller simultaneous Humility + True Conviction faults with 613.7m.
    let mut g = setup(
        &[HUMILITY, TRUE_CONVICTION, LIGHTFOOT_TECHNIQUE],
        "any; 0B Humility; 0B True Conviction; 0B Grizzly Bears; 0H Lightfoot Technique; 0B Plains*2; libs Forest*6",
    );
    exec(&mut g, "cast 3; t 2; pay 4,5");
    let mut result = Driver::settle(&mut g, u64::MAX);
    for _ in 0..8 {
        let Advance::AwaitingDecision(r) = &result else {
            break;
        };
        let ans = default_answer(r);
        g.reply(r, ans);
        result = Driver::settle(&mut g, u64::MAX);
    }
    assert!(
        matches!(&result, Advance::Fault(reason) if reason.contains("613.7m")),
        "{result:?}"
    );
}
