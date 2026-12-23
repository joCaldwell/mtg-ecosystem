//! Mana abilities that cost more than a tap or do more than add mana.
//! CR 601.2g, 602.5b, 605.1a, 605.3a-c, 608.2c.
use mtg_witness::{record, run_cases};

const ALCHEMIST: &str = record!("97e18a8d-9068-4782-a744-280d28c68228");
const BATTERY: &str = record!("8ceb295c-a611-4ac7-940b-557bf60f8a8b");
const BLOOM: &str = record!("fbb0f73b-5e30-4632-99c1-e49582e41f8d");
const BURNWILLOWS: &str = record!("d33c3fbb-8306-4c2d-b0dd-88f12639da94");
const CINDER: &str = record!("3c9535a2-7995-42de-a56f-0a445f2dd697");
const COMPASS: &str = record!("b5e9599f-9561-4e3f-9904-9a4dab98cabb");
const DIAMOND: &str = record!("ee6099b0-fb1f-42f1-b862-7708c6e36d05");
const DISPOSAL: &str = record!("dcd12cb6-6920-4bff-af73-104ad32f7d59");
const ELF: &str = record!("84a666a0-e453-4b34-815c-48dbfc9b4f4b");
const GUILDGATE: &str = record!("ad1712d8-809f-410c-8b91-ffe6fb8a69a1");
const HOLLOWS: &str = record!("1745fd57-467c-45f9-a46e-b9a2af87ec87");
const INITIATE: &str = record!("23f93411-f83c-4ed2-abed-99cf905f7d7f");
const MINE: &str = record!("0c828f10-4775-492f-9224-1e2814ad2cad");
const OGRE: &str = record!("826d4279-1576-4898-a1c2-26fd547fb0d0");
const OVERABUNDANCE: &str = record!("b1ee0503-be92-4a06-89cd-5dfa937930d3");
const PLAZA: &str = record!("5ff1d6d8-8cea-4a25-90d9-b575f4c99bc8");
const REEF: &str = record!("130a8cf5-1354-4d17-91c8-c073642eb3db");
const REFLECTION: &str = record!("362b7838-3b70-4a00-8c26-1c8b8a3b6acf");
const REMEDY: &str = record!("51b114cd-c174-4d74-a854-07c68b41fc9d");
const SALVE: &str = record!("8da8644c-75a1-4fe9-8e94-900d948d631c");
const SEXTANT: &str = record!("97ba11a1-16cd-47ee-a187-1e919c468e4e");
const SUN: &str = record!("09b895ff-e729-48d1-bfc1-ea5fd7adda6a");
const VESSEL: &str = record!("d8afd7b0-7cd0-4caf-ac43-a0e24a93ca09");
const VIVI: &str = record!("0452be2a-e97a-4269-a9e3-b616265ecb2e");

#[test]
fn mana_abilities_pay_and_do_more_than_tap_and_add() {
    run_cases(&[
        (
            "CR 605.3a: a converter without a tap pays for a black spell with blue mana",
            &[INITIATE],
            "any; 0B Bog Initiate; 0B Island; 0H Typhoid Rats",
            "cast 2; mana 0; mana 1; finish; req; finish; settle",
            "zone 2=B; tap 0=n; tap 1=y",
        ),
        (
            "CR 605.3a: one creature's green mana pays for its own conversion",
            &[ELF],
            "any; 0B Skyshroud Elf; 0H Lightning Bolt",
            "cast 1; t p1; mana 0.1.0; mana 0.0; finish; req; finish; settle",
            "life 1=37; tap 0=y",
        ),
        (
            "CR 602.5b, 732.1: three conversions, no fourth, and cancelling gives all back",
            &[CINDER],
            "any; 0B Manaforge Cinder; 0B Island*4; 0H Infest",
            "cast 5; mana 0.0.0; mana 1; finish; req; mana 0.0.0; mana 2; finish; req; \
             mana 0.0.0; mana 3; finish; req; chk can_mana 0=n; restore; cancel; \
             chk tap 1=n; chk tap 3=n; chk zone 5=H0; chk can_mana 0=y",
            "mana 0=-",
        ),
        (
            "CR 119.4: life pays for mana as often as it lasts",
            &[OGRE],
            "any; life 0=7; 0B Treasonous Ogre; 0H Lightning Bolt",
            "mana 0; req; mana 0; req; chk can_mana 0=n; chk life 0=1; cast 1; t p1; finish; settle",
            "life 1=37; mana 0=R:1",
        ),
        (
            "CR 605.1a: the added mana comes first, then the last counter's land is sacrificed",
            &[MINE],
            "any; 0H Gemstone Mine",
            "land 0; req; chk ctr 0:mining=3; mana 0; col B; req; to_main 0; mana 0; col B; req; \
             chk zone 0=B; to_main 0; mana 0; col B; req; recover",
            "zone 0=G0; mana 0=B:1; stack=0",
        ),
        (
            "CR 502.3: a land that skips only your next untap step",
            &[HOLLOWS],
            "any; 0B Mogg Hollows",
            "mana 0; pick 1; col R; req; to_main 0; chk tap 0=y; restore; to_main 0",
            "tap 0=n",
        ),
        (
            "CR 603.7, 605.1a: a card drawn later leaves it a mana ability",
            &[SEXTANT],
            "any; 0B Barbed Sextant; 0B Island",
            "mana 0; mana 1; finish; col R; req; chk mana 0=R:1; chk stack=0; chk hand 0=0; \
             to_turn 1; to Main",
            "hand 0=1",
        ),
        (
            "CR 119.3, 614.1a: the life each opponent gains is replaced as the mana is made",
            &[BURNWILLOWS, REMEDY],
            "any; 0B Grove of the Burnwillows; 0B Tainted Remedy",
            "mana 0; pick 1; col R; req",
            "life 1=39; life 2=39; mana 0=R:1; stack=0",
        ),
        (
            "CR 602.5: an ability activated only as an instant is no help in the middle of a cast",
            &[DIAMOND],
            "any; 0B Lion's Eye Diamond; 0B Mountain; 0H Lightning Bolt*2",
            "cast 2; t p1; chk can_mana 0=n; cancel; mana 0; pick 0; col R; req",
            "mana 0=R:3; zone 0=G0; hand 0=0",
        ),
        (
            "CR 601.2h, 732.1: both cards to discard are exiled for mana; the cast is undone, not they",
            &[BLOOM, DISPOSAL],
            "any; 0B Cadaverous Bloom; 0B Swamp*4; 0B Grizzly Bears; 0H Ruthless Disposal; \
             0H Island*2; 1B Grizzly Bears*2",
            "cast 6; t 9,10; mana 0; pickc 7; pick 0; req; chk zone 7=E; restore; \
             mana 0; pickc 8; pick 0; req; cancel; req",
            "zone 6=H0; zone 7=E; zone 8=E; zone 5=B; mana 0=B:4; stack=0",
        ),
    ]);
}

/// CR 105.4, 106.1, 106.5, 106.7, 605.1b, 605.4a.
#[test]
fn mana_abilities_make_any_amount_of_any_colors() {
    run_cases(&[
        (
            "CR 106.1: two mana of different colors",
            &[VESSEL],
            "any; 0B Firemind Vessel",
            "mana 0; pick 2; req",
            "mana 0=W:1,R:1",
        ),
        (
            "CR 119.3: as much of one color as life was gained, and none before",
            &[ALCHEMIST, SALVE],
            "any; 0B Accomplished Alchemist*2; 0B Plains; 0H Healing Salve",
            "mana 0; pick 1; req; chk mana 0=-; chk tap 0=y; \
             cast 3; mode 0; t p0; pay 2; settle; mana 1; pick 1; col U; req",
            "mana 0=U:3; life 0=43",
        ),
        (
            "CR 106.7: a type a Gate you control could produce, not an opponent's",
            &[PLAZA, GUILDGATE],
            "any; 0B Plaza of Harmony*2; 0B Azorius Guildgate; 1B Forest",
            "mana 0; pick 1; col W; req; mana 1; pick 1; col U; req",
            "mana 0=W:1,U:1",
        ),
        (
            "CR 106.5, 106.7: a color of your basic lands; none of them, no mana",
            &[COMPASS, GUILDGATE],
            "any; 0B Star Compass; 0B Mountain; 1B Star Compass; 0B Azorius Guildgate",
            "mana 0; req; to_main 1; mana 2; req; chk tap 2=y",
            "mana 0=-; mana 1=-",
        ),
        (
            "CR 605.1b: two more mana of any colors as the land is tapped",
            &[REFLECTION],
            "any; 0H Dawn's Reflection; 0B Forest*4; libs Forest*6",
            "cast 0; t 1; pay 1..=4; settle; to_main 1; to_main 0; mana 1; cols U,R; req",
            "mana 0=G:1,U:1,R:1; stack=0",
        ),
        (
            "CR 605.4a, 732.1: the damage a tap did isn't undone with the spell",
            &[OVERABUNDANCE],
            "any; 0B Overabundance; 0B Forest; 0H Grizzly Bears",
            "cast 2; mana 1; req; chk life 0=39; restore; cancel",
            "life 0=39; tap 1=y; mana 0=G:2; zone 2=H0; stack=0",
        ),
        (
            "CR 605.1b: one more for each ability, tapped for or not, not for each mana",
            &[SUN, REEF],
            "any; 0H Caged Sun; 0B Island*6; 0B Dreadship Reef; libs Island*6",
            "cast 0; pay 1..=6; choice; col U; settle; to_main 1; to_main 0; \
             use 7 pay=1; settle; to_main 1; to_main 0; \
             mana 1; req; chk mana 0=U:2; mana 7; req; pick 1; req; num 1; req; req; pay -; req; col U; req",
            "mana 0=U:3; tap 7=n",
        ),
        (
            "CR 602.2b: one, and one more for each counter removed",
            &[BATTERY],
            "any; 0B Red Mana Battery; 0B Mountain*2; libs Island*6",
            "use 0 pay=1,2; settle; to_main 1; to_main 0; mana 0; num 1; req; pick 0; req",
            "mana 0=R:2; ctr 0:charge=0",
        ),
        (
            "CR 602.5b: for {0}, as much as its power, once each turn",
            &[VIVI],
            "any; 0B Vivi Ornitier; 0B Mountain*2; 0H Lightning Bolt*2",
            "cast 3; t p1; pay 1; settle; cast 4; t p1; pay 2; settle; \
             mana 0; cols U,R; req; chk can_mana 0=n; chk tap 0=n; recover",
            "mana 0=U:1,R:1; life 1=32",
        ),
    ]);
}
