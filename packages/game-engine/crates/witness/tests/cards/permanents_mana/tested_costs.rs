//! Parts of a cost that only some mana pays: {S} and "spend only".
//! CR 107.4h, 118.7a, 601.2f-h, 602.2b, 609.4b, 702.51a.
use mtg_witness::{record, run_cases};

const CHILLER: &str = record!("5607bc18-f3b7-40b0-b97d-2e06affa99ac");
const GOLEM: &str = record!("29b925e9-1e98-471c-9b23-e0372ac86485");
const GROUNDS: &str = record!("8de3eabe-9a8f-4865-beef-a4888c081d39");
const ORRERY: &str = record!("95c3976c-33f3-490b-bfd3-7f1af2fe0416");
const CONSUME: &str = record!("861fa80d-99e0-4332-a2b8-5aa959fd41a4");
const MEDALLION: &str = record!("bccb06f1-8839-4104-9ffa-c79a817f8378");
const RATS: &str = record!("104095ed-55e3-408e-bf70-4fe06bb16d2f");
const SCULPTOR: &str = record!("96b87445-6362-4a17-91b2-cbf203fd03fd");
const SNOW: &str = record!("5b2460a5-6ae5-4cad-ba94-1a9e98e6e4c0");
const SUPERION: &str = record!("43dac6fa-4cdf-49ec-9e11-2e5e8f9f928b");
const WAND: &str = record!("3d175a59-c1b4-43b8-8a1f-f7cbcefe130e");

#[test]
fn only_some_mana_pays_a_tested_part() {
    run_cases(&[
        (
            "CR 107.4h, 118.7a: a reduction leaves {S}, which other mana doesn't pay",
            &[GOLEM, SCULPTOR, SNOW],
            "any; 0H Icehide Golem; 0B Etherium Sculptor; 0B Island; 0B Snow-Covered Island",
            "cast 0; req; chk cost=0+S; mana 2; finish; chk zone 0=H0; cast 0; pay 3; settle",
            "zone 0=B; mana 0=U:1",
        ),
        (
            "CR 702.51a: a creature that convokes pays no {S}",
            &[GOLEM, WAND, SNOW],
            "any; 0H Icehide Golem; 0B Wand of the Worldsoul; 0B Grizzly Bears; 0B Snow-Covered Island",
            "act 1; pass 4; cast 0; req; chk no_offer=2; pay 3; settle",
            "zone 0=B; tap 2=n",
        ),
        (
            "CR 118.7a, 602.2b: {4}{S}{S} less {2} is {2}{S}{S}",
            &[CHILLER, GROUNDS, SNOW],
            "any; 0B Chillerpillar; 0B Training Grounds; 0B Snow-Covered Island*2; 0B Island*3",
            "act 0; req; chk cost=2+S,S; mana 4; mana 5; mana 6; mana 2; finish; chk tap 2=y; \
             act 0; restore; mana 3; finish; settle",
            "pt 0=5/5; mana 0=U:1",
        ),
        (
            "CR 601.2h: only black mana pays for this X",
            &[RATS],
            "any; 0B Crypt Rats; 0B Swamp*2; 0B Forest; life 1=20",
            "act 0; x 3; mana 1; mana 2; mana 3; finish; chk life 1=20; \
             act 0; x 2; finish; settle",
            "life 1=18; zone 0=G0; mana 0=G:1",
        ),
        (
            "CR 118.7a, 601.2f: the price of a spell whose X only some mana may pay",
            &[CONSUME, MEDALLION],
            "any; 0H Consume Spirit; 0B Swamp*3; 0B Forest; 0B Jet Medallion",
            "chk can_cast 0=Cast Consume Spirit=X1+B~1; cast 0; x 3; t p1; pay 1..=4; settle",
            "life 1=37; life 0=43",
        ),
        (
            "CR 609.4b: any mana does where it is spent as though of any color",
            &[RATS, ORRERY],
            "any; 0B Crypt Rats; 0B Chromatic Orrery; 0B Swamp; 0B Forest; life 1=20",
            "act 0; x 2; mana 2; mana 3; finish; settle",
            "life 1=18; mana 0=-",
        ),
        (
            "CR 601.2f: the whole price of a spell only creatures' mana casts",
            &[SUPERION],
            "any; 0H Myr Superion; 0B Llanowar Elves*2; 0B Swamp*2",
            "cast 0; mana 3; mana 4; mana 1; finish; chk zone 0=H0; cast 0; mana 2; finish; settle",
            "zone 0=B; mana 0=B:2",
        ),
    ]);
}
