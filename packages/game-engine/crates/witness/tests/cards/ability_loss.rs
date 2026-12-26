//! Static ability loss, type replacement, land type grants, dependencies, and APNAP timestamps.
//! CR 113.10, 205.1a-b, 205.3d, 205.4b, 302.6, 305.6-7, 604.3a, 613.1d/f, 613.4a-b, 613.6-8, 614.12, 700.5.
use mtg_witness::{exec, record, run_cases, setup};

const KENRITHS_TRANSFORMATION: &str = record!("a492a323-df8a-40fd-bff0-50091baa7700");
const MYSTIC_SUBDUAL: &str = record!("fdd423d5-f19b-4bb2-98ca-75cc3c058d32");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const BLOOD_MOON: &str = record!("94fac5fe-97d5-4c12-a80c-8efff9d853ae");
const SONG_OF_THE_DRYADS: &str = record!("7c3944fa-7c86-4979-85a9-86196aa94594");
const HELIOD: &str = record!("4ea488b2-5ba0-4565-b928-570c8e03b926");
const LIGHTFOOT_TECHNIQUE: &str = record!("601b7481-19fc-4779-950e-883a9a22aec3");
const LORD_OF_ATLANTIS: &str = record!("cc7f290f-ca00-4285-9bdb-4b4402444f30");
const KIORAS_FOLLOWER: &str = record!("22c044ad-77d7-4c93-953d-e2daa9686ff7");
const TARMOGOYF: &str = record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd");
const LLANOWAR_ELVES: &str = record!("68954295-54e3-4303-a6bc-fc4547a4e3a3");
const KEIGA: &str = record!("521b1598-58c6-47a0-a7b3-021d70bf2b05");
const COMMAND_TOWER: &str = record!("0895c9b7-ae7d-4bb3-af17-3b75deb50a25");
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");
const CRUMBLING_NECROPOLIS: &str = record!("7190debf-708b-4f41-9714-0d0a5bd5a74e");
const TRUE_CONVICTION: &str = record!("fc299c1c-50f3-492a-b6b8-a3664bb72ab7");
const DARU_WARCHIEF: &str = record!("3fce53fb-6914-4f43-b46b-18ca32ab21b2");
const BLAZING_ARCHON: &str = record!("82a70e4c-01ed-4280-80e4-86cb2bf6e63d");
const OPALESCENCE: &str = record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
const DYNASTORIAN: &str = record!("09b7ea91-2620-4c45-af3c-60bbeab89966");
const ANGELIC_DESTINY: &str = record!("8ba36878-0816-44c7-b543-8ebfc28c2ecd");
const LIVING_LANDS: &str = record!("8f0179fe-6d7d-49cc-ab06-d3b402c6fc8d");
const YAVIMAYA: &str = record!("8dd5f5af-d2d8-4356-8617-8381081b930c");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");

/// CR 613.1f, 707.2: every seat is told that a permanent's printed abilities are gone, until they return.
#[test]
fn a_permanent_without_its_printed_abilities_says_so() {
    let mut g = setup(
        &[KEIGA, KENRITHS_TRANSFORMATION, DISENCHANT],
        "any; 0B Keiga, the Tide Star; 0B Grizzly Bears; 0H Kenrith's Transformation; 0H Disenchant; 0B Forest*2; 0B Plains*2; libs Forest*6",
    );
    let keiga = ["521b1598-58c6-47a0-a7b3-021d70bf2b05"];
    for (script, expected) in [
        ("play 2 t=0 pay=4,5; settle", &keiga[..]),
        ("play 3 t=2 pay=6,7; settle", &[]),
    ] {
        exec(&mut g, script);
        for seat in [0, 1] {
            let mut objects = g.observe_seat(seat).view.objects;
            objects.retain(|o| o.printed_abilities_lost);
            let lost: Vec<_> = objects.iter().map(|o| o.oracle_id.as_str()).collect();
            assert_eq!(lost, expected, "seat {seat} after {script}");
        }
    }
}

/// CR 305.7: every seat is told that a land's basic land types were set, not only added to.
#[test]
fn a_land_whose_basic_land_types_were_set_says_so() {
    const TOXICRENE: &str = record!("fbfe98f0-110b-4d4b-9240-2767b08acf68");
    const URBORG: &str = record!("db6174d7-211d-4817-b8e4-8384594c83f9");
    let mut g = setup(
        &[COMMAND_TOWER, TOXICRENE, URBORG, BLOOD_MOON],
        "any; 0B Command Tower; 1B Toxicrene; 1B Urborg, Tomb of Yawgmoth; 0H Blood Moon; 0B Mountain*3",
    );
    let moon = "cast 3; mana 4; col R; mana 5; col R; mana 6; col R; finish; settle";
    for (script, set) in [("chk subtypes 0=Swamp", false), (moon, true)] {
        exec(&mut g, script);
        for seat in [0, 1] {
            let mut objects = g.observe_seat(seat).view.objects;
            objects.retain(|o| COMMAND_TOWER.contains(&o.oracle_id) && o.printed_abilities_lost);
            assert_eq!(objects[0].basic_land_types_set, set, "seat {seat}");
        }
    }
}

/// CR 108.4a, 113.6b, 302.6, 605.3a: live grants from an owner's graveyard.
#[test]
fn graveyard_grants() {
    const ANGER: &str = record!("eaabd151-2160-4bff-82c0-3fa88659be98");
    const PORTAL: &str = record!("8d7e05ba-5406-4d5e-bb8f-a4a6f3b0eaa7");
    const SURVIVAL: &str = record!("119d719d-e965-45b4-9bc9-ac03211b10c2");
    const RAIN_OF_FILTH: &str = record!("aa77980d-0434-40f0-990f-1c8c50610174");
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
        (
            "an ability with a chosen cost is offered when a land sacrificed for mana gives its colour from the graveyard",
            &[PORTAL, SURVIVAL, RAIN_OF_FILTH],
            "any; 0B Survival of the Fittest; 0B Riftstone Portal; 0B Swamp*2; 0H Rain of Filth; 0H Grizzly Bears; libs Forest*6",
            "chk can_act 0=n; play 4 pay=3 check; chk can_act 0=y; act 0; mana 1; pick 1; mana 2; pick 2; col G; finish; pickc 5; req; recover",
            "zone 1=G0; zone 5=G0; stack=1",
        ),
    ]);
}

/// Core layer-4/6/7 ability loss, CDA removal, Humility, Heliod devotion, Blood Moon/Yavimaya
/// dependencies, and APNAP simultaneous timestamps.
#[test]
fn ability_loss_layers_dependencies_and_land_types() {
    run_cases(&[
        (
            "CR 208.5: an animated artifact loses the only ability that sets its toughness",
            &[
                record!("98066238-28f8-41e3-903a-d367927f23ca"),
                record!("c1cbbda0-e02b-4b9c-8669-ea87ca629520"),
            ],
            "any; 0H Chimeric Mass; 0B Island*6; 0H Dress Down; libs Forest*8",
            "cast 0; x 3; pay 1..=3; settle; use 0 pay=4 check; chk pt 0=3/3; play 7 pay=5,6 check; recover",
            "zone 0=G0",
        ),
        (
            "CR 406.3: losing the permission prevents new viewers but does not revoke existing ones",
            &[
                record!(witness_only "4993e373-4b76-4582-a789-6a3123e7ca89"),
                HUMILITY,
                record!(witness_only "67cf6ba1-55ad-4008-ba1f-96c363a96b16"),
            ],
            "any; 0B Bane Alley Broker; 0H Island; 0H Humility; 0B Plains*4; 1H Kefnet's Last Word; 1B Island*4; libs Forest*12",
            "act 0; choice; pickc 1; settle; play 2 pay=3..=6; to_main 1; play 7 t=0 pay=8..=11; recover",
            "ctrl 0=1; seen 0,E=1; seen 1,E=0",
        ),
        (
            "grant before loss loses flying, counter still adds over 3/3 Elk",
            &[KENRITHS_TRANSFORMATION, LIGHTFOOT_TECHNIQUE],
            "any; 0B Grizzly Bears; 0H Kenrith's Transformation; 0H Lightfoot Technique; 0B Forest*2; 0B Plains*2; libs Forest*6",
            "play 2 t=0 pay=5,6 check; play 1 t=0 pay=3,4 check",
            "kw 0=-; pt 0=4/4",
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
            "an effect that starts in layer 4 keeps applying once Humility took its ability",
            &[
                HUMILITY,
                record!("90569b99-8b63-4d2e-b7de-b578b8adbdcb"), // Circle of the Moon Druid
            ],
            "0B Humility; 0B Circle of the Moon Druid; libs Forest*6",
            "chk subtypes 1=Bear; chk pt 1=4/2; to_turn 1",
            "subtypes 1=Human,Elf,Druid; pt 1=1/1; kw 1=-",
        ),
        (
            "Living Lands depends on Yavimaya regardless of entry order",
            &[LIVING_LANDS, YAVIMAYA],
            "any; 0B Mountain; 1B Island; 0B Living Lands; 0B Yavimaya, Cradle of Growth; libs Forest*6",
            "",
            "has_type 0=Creature; subtypes 0=Mountain,Forest; pt 0=1/1; mana_abils 0=R,G; has_type 1=Creature; subtypes 1=Island,Forest; pt 1=1/1; mana_abils 1=U,G; subtypes 3=Forest; pt 3=1/1; mana_abils 3=G",
        ),
        (
            "Heliod devotion toggles Creature and God subtype",
            &[HELIOD, DARU_WARCHIEF, BLAZING_ARCHON],
            "any; 0B Heliod, God of the Sun; 0B Daru Warchief; 0B Blazing Archon; libs Forest*6",
            "",
            "has_type 0=Creature; subtypes 0=God; pt 0=5/6; has_kw 1=vigilance",
        ),
        (
            "APNAP simultaneous timestamps: active Humility yields to opponent True Conviction",
            &[TRUE_CONVICTION, HUMILITY],
            "any; 0B Humility; 1B True Conviction; 1B Grizzly Bears; libs Forest*6",
            "",
            "has_kw 2=double strike; has_kw 2=lifelink; pt 2=1/1",
        ),
        (
            "one player's simultaneous Humility goes before True Conviction, listed later",
            &[HUMILITY, TRUE_CONVICTION],
            "any; 0B Humility; 0B True Conviction; 0B Grizzly Bears; libs Forest*6",
            "to PostcombatMain",
            "has_kw 2=double strike; has_kw 2=lifelink; pt 2=1/1",
        ),
        (
            "one player's simultaneous Opalescence, listed later, sets Humility's size",
            &[HUMILITY, OPALESCENCE],
            "0B Humility; 0B Opalescence; libs Forest*6",
            "",
            "pt 0=4/4; kind 1=Enchantment",
        ),
        (
            "Auras returned together keep one order in every layer: the later Elk is no Angel and can't fly",
            &[DYNASTORIAN, ANGELIC_DESTINY, KENRITHS_TRANSFORMATION],
            "any; 0B Eiganjo Dynastorian; 0B Grizzly Bears; 0B Plains*4; 0G Angelic Destiny; 0G Kenrith's Transformation; libs Forest*6",
            "atk 0->1,1->1; to PostcombatMain; cast T0; pay 2,3,4,5; to_choice; pick 1; pick 1; settle; recover",
            "subtypes 1=Elk; kw 1=-; pt 1=7/7",
        ),
    ]);
}

/// CR 205.1a, 303.4m, 305.7, 611.2e, 613.8, 704.5j: printed and resolving effects set, add and
/// remove card types, land types and supertypes in one order.
#[test]
fn printed_and_resolving_type_changes_share_layer_four() {
    const URBORG: &str = record!("db6174d7-211d-4817-b8e4-8384594c83f9");
    const SPREADING_SEAS: &str = record!("af32757c-9d3c-4f6c-a6fa-d5729a440382");
    const SLIMY_KAVU: &str = record!("95625072-c457-4224-b509-5feaa35e9ca6");
    const ASHAYA: &str = record!("162572f2-1757-42e9-bd97-e6bd9a762c0e");
    const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
    const HIDDEN_GIBBONS: &str = record!("2315b044-bfd2-40dd-a73e-4cf064b36999");
    const BOLT: &str = record!("4457ed35-7c10-48c8-9776-456485fdf070");
    const JEST: &str = record!("5bc66b2d-a93c-449d-a090-b61e1613aa15");
    const LEYLINE: &str = record!("bc9f159b-984d-4b9f-8904-b38b5cb79636");
    const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
    const VITALITY: &str = record!("3577c47e-76d3-4659-b922-31c4b74be3a0");
    run_cases(&[
        (
            "an Urborg made an Island makes no Swamps",
            &[URBORG, SPREADING_SEAS],
            "any; 0B Urborg, Tomb of Yawgmoth; 0B Forest; 0H Spreading Seas; 0B Island*2; libs Forest*6",
            "chk subtypes 1=Forest,Swamp; cast 2; t 0; mana 3; col U; mana 4; col U; finish; settle",
            "subtypes 0=Island; mana_abils 0=U; subtypes 1=Forest; mana_abils 1=G",
        ),
        (
            "a land made a Swamp by a resolved effect loses its own mana ability for the turn",
            &[SLIMY_KAVU, CRUMBLING_NECROPOLIS],
            "any; 0B Slimy Kavu; 0B Crumbling Necropolis; libs Forest*6",
            "use 0 t=1; settle; chk subtypes 1=Swamp; chk mana_abils 1=B; to_turn 1",
            "subtypes 1=-; mana_abils 1=U,B,R",
        ),
        (
            "the Swamp a creature land became waits for a newer Ashaya",
            &[ASHAYA, SLIMY_KAVU, LLANOWAR_ELVES, CLOUDSHIFT],
            "any; 0B Ashaya, Soul of the Wild; 0B Slimy Kavu; 0B Llanowar Elves; 0H Cloudshift; 0B Plains; libs Forest*6",
            "use 1 t=2; settle; play 3 t=0 pay=4; settle",
            "subtypes 2=Elf,Druid,Swamp; mana_abils 2=B; has_type 2=Creature; pt 0=4/4",
        ),
        (
            "an enchantment that becomes a creature is no enchantment",
            &[HIDDEN_GIBBONS, BOLT],
            "any; 0B Hidden Gibbons; 1H Lightning Bolt; 1B Mountain; libs Forest*6",
            "pass; play 1 t=p0 pay=2; settle",
            "kind 0=Creature; subtypes 0=Ape; pt 0=4/4; life 0=37",
        ),
        (
            "one effect removes abilities and sets type, color and size of all a player's creatures",
            &[LLANOWAR_ELVES, KEIGA, JEST],
            "any; 1B Llanowar Elves; 1B Keiga, the Tide Star; 0H Polymorphist's Jest; 0B Island*3; libs Forest*6",
            "play 2 t=p1 pay=3,4,5; settle",
            "subtypes 0=Frog; mana_abils 0=-; pt 0=1/1; kw 1=-; col 0=U; pt 1=1/1",
        ),
        (
            "two copies made legendary meet the legend rule",
            &[LEYLINE],
            "any; 0B Grizzly Bears*2; 1B Grizzly Bears; 0H Leyline of Singularity; 0B Island*4; libs Forest*6",
            "play 3 pay=4,5,6,7 prio; choice; pick 0; settle",
            "zone 0=B; zone 1=G0; zone 2=B",
        ),
        (
            "\"enchanted creature\" is no test: the older Elk stops the newer Opalescence",
            &[
                OPALESCENCE,
                HIDDEN_GIBBONS,
                KENRITHS_TRANSFORMATION,
                DISENCHANT,
            ],
            "any; 0B Opalescence; 0B Hidden Gibbons; 0H Kenrith's Transformation; 0H Opalescence; 0H Disenchant; 0B Forest*3; 0B Plains*6; libs Forest*6",
            "play 2 t=1 pay=5,6,7; settle; play 3 pay=8..=11; settle; play 4 t=0 pay=12,13; settle",
            "zone 0=G0; attach 2=1; kind 1=Creature; subtypes 1=Elk; pt 1=3/3",
        ),
        (
            "a creature returns as an enchantment under its owner, once",
            &[VITALITY, MURDER, DISENCHANT],
            "any; 1>0B Enduring Vitality; 0B Grizzly Bears; 0H Murder; 0H Disenchant; 0B Swamp*3; 0B Plains*2; libs Forest*6",
            "play 2 t=0 pay=4,5,6; settle; chk zone 0=B; chk ctrl 0=1; chk kind 0=Enchantment; chk no_pt 0=y; chk mana_abils 1=-; restore; \
             play 3 t=0 pay=7,8; settle",
            "zone 0=G1",
        ),
    ]);
}

/// CR 107.1b, 608.2h, 611.2d, 613.4b-c: a base power or toughness set alone or read from another
/// object, under a pump and below zero.
#[test]
fn base_stats_set_alone_or_read_from_another_object() {
    const MAHA: &str = record!("129476ae-9dab-4e04-8e8e-f249afd56ff9");
    const GIANT_GROWTH: &str = record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24");
    const MANGLER: &str = record!("d5a4edda-fb04-43fa-8e0e-cc9f19b0776b");
    const MUTATION: &str = record!("ab78fa13-f599-4d08-bd27-d3d8740ae58f");
    const YEARLING: &str = record!("2d785e3e-8e19-4eea-b09f-9a30c792dba1");
    const DREADMAW: &str = record!("08c7db90-c0cf-4482-b7ee-bb033e5996d2");
    const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
    const FRACTALIZE: &str = record!("9e7bd032-8946-4d72-9910-b224823bc940");
    run_cases(&[
        (
            "a base toughness set alone leaves the power and lies under a pump",
            &[MAHA, GIANT_GROWTH],
            "any; 0B Maha, Its Feathers Night; 1B Grizzly Bears; 0H Giant Growth; 0B Forest; libs Forest*6",
            "chk pt 1=2/1; play 2 t=1 pay=3; settle",
            "pt 1=5/4; pt 0=6/5",
        ),
        (
            "a base power read below zero keeps its sign and stays when its source changes",
            &[MANGLER, MUTATION, GIANT_GROWTH],
            "any; 0B Riptide Mangler; 1B Grizzly Bears; 0H Spontaneous Mutation; 0H Giant Growth; 0B Island*3; 0B Forest; 0G Forest*5; libs Forest*6",
            "play 2 t=1 pay=4; settle; use 0 t=1 pay=5,6; settle; chk pt 0=-3/3; play 3 t=0 pay=7; settle; chk pt 0=0/6; to_turn 1",
            "pt 1=-4/2; pt 0=-3/3",
        ),
        (
            "an optional base power reads a creature that has died as it last was",
            &[YEARLING, DREADMAW, MURDER],
            "any; 0B Belligerent Yearling; 0H Colossal Dreadmaw; 0H Murder; 0B Forest*6; 0B Swamp*3; libs Forest*6",
            "play 1 pay=3..=8 prio; pass 4; req; play 2 t=1 pay=9,10,11 prio; pass 4; req; chk zone 1=G0; choice; opt y; settle",
            "zone 1=G0; pt 0=6/2",
        ),
        (
            "a base size of the announced X plus one",
            &[FRACTALIZE],
            "any; 0B Grizzly Bears; 0H Fractalize; 0B Island*3; libs Forest*6",
            "play 1 x=2 t=0 pay=2,3,4; settle",
            "pt 0=3/3; subtypes 0=Fractal; col 0=G,U",
        ),
    ]);
}
