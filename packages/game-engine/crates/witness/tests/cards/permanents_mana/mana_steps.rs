//! Mana abilities that cost more than a tap or do more than add mana.
//! CR 601.2g, 602.5b, 605.1a, 605.3a-c, 608.2c.
use mtg_witness::{record, run_cases};

const BLOOM: &str = record!("fbb0f73b-5e30-4632-99c1-e49582e41f8d");
const BURNWILLOWS: &str = record!("d33c3fbb-8306-4c2d-b0dd-88f12639da94");
const CINDER: &str = record!("3c9535a2-7995-42de-a56f-0a445f2dd697");
const DIAMOND: &str = record!("ee6099b0-fb1f-42f1-b862-7708c6e36d05");
const DISPOSAL: &str = record!("dcd12cb6-6920-4bff-af73-104ad32f7d59");
const ELF: &str = record!("84a666a0-e453-4b34-815c-48dbfc9b4f4b");
const HOLLOWS: &str = record!("1745fd57-467c-45f9-a46e-b9a2af87ec87");
const INITIATE: &str = record!("23f93411-f83c-4ed2-abed-99cf905f7d7f");
const MINE: &str = record!("0c828f10-4775-492f-9224-1e2814ad2cad");
const OGRE: &str = record!("826d4279-1576-4898-a1c2-26fd547fb0d0");
const REMEDY: &str = record!("51b114cd-c174-4d74-a854-07c68b41fc9d");
const SEXTANT: &str = record!("97ba11a1-16cd-47ee-a187-1e919c468e4e");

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
