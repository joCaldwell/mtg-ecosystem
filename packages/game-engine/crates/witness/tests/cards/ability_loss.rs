//! Static ability loss, type replacement, land type grants, dependencies, and APNAP timestamps.
//! CR 113.10, 205.1a-b, 205.3d, 205.4b, 302.6, 305.6-7, 604.3a, 613.1d/f, 613.4a-b, 613.6-8, 614.12, 700.5.
use mtg_witness::{record, run_cases};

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

/// Core layer-4/6/7 ability loss, CDA removal, Humility, Heliod devotion, Blood Moon/Yavimaya
/// dependencies, and APNAP simultaneous timestamps.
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
