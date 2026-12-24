//! CR 604.1, 611.3a, 613.6: what a static ability looks at, read as the first
//! layer of its effect begins: colours and equipment for a keyword, keywords
//! for power, and everything for a cost.
use mtg_witness::{record, run_cases};

const MUDBRAWLER_COHORT: &str = record!("788bd9ae-b78e-4c86-bf12-d4e19780491a");
const DWARVEN_SONG: &str = record!("29b7a220-cfcf-4b44-a5fb-737fd47d46cb");
const KITESAIL_CORSAIR: &str = record!("6103f294-f920-4307-af80-d44cc71167fd");
const SULTAI_RUNEMARK: &str = record!("59410454-93ff-41f0-ab62-cdaf156163d0");
const KEMBA: &str = record!("93c97e1a-bd7e-4307-8ada-58f53a887cf8");
const LIGHTNING_GREAVES: &str = record!("ca204b66-8d0c-431a-8d34-282f7c2d17da");
const SKITTISH_KAVU: &str = record!("55722e42-a729-4289-895f-be913398c434");
const SPECTRAL_CLOAK: &str = record!("fadfa9f9-d096-4083-8630-1c18928133ff");
const DAUTHI_WARLORD: &str = record!("42bb6537-fa54-43b7-84f2-dea41adc35fd");
const DAUTHI_MERCENARY: &str = record!("1b57c480-e2c5-44cd-820f-e208041bfd18");
const KHALNI_HYDRA: &str = record!("d4649dd8-9a30-4f7e-8b9d-8edee8b2dbd7");
const FUTURIST_OPERATIVE: &str = record!("9f53aac8-f21f-4928-af8f-65b40cb9149c");
const CAVE_WURM: &str = record!("ac5294c6-bc79-4a0f-b8b3-52b554561e38");

const PETRIFY: &str = record!("ebec110e-aff3-48aa-abf6-309dd2ffb478");

#[test]
fn static_abilities_read_what_earlier_layers_settled() {
    run_cases(&[
        (
            "a creature made red counts as another red creature",
            &[MUDBRAWLER_COHORT, DWARVEN_SONG],
            "0B Mudbrawler Cohort; 0B Grizzly Bears; 0H Dwarven Song; 0B Mountain; libs Island*6",
            "chk pt 0=1/1; cast 2; t 1; pay 3; settle; chk pt 0=2/2; recover; next_turn",
            "pt 0=1/1",
        ),
        (
            "a bonus for attacking ends with combat",
            &[KITESAIL_CORSAIR],
            "0B Kitesail Corsair; libs Island*6",
            "chk no_kw 0=flying; atk 0->1; pass 1; chk has_kw 0=flying; recover; settle; to End",
            "no_kw 0=flying; life 1=38",
        ),
        (
            "an Aura gives a keyword while a green or blue permanent is there",
            &[SULTAI_RUNEMARK, DWARVEN_SONG],
            "0B Storm Crow; 0B Grizzly Bears; 0H Sultai Runemark; 0B Swamp*3; 0B Mountain; 0H Dwarven Song; libs Island*6",
            "cast 2; t 1; pay 3,4,5; settle; chk has_kw 1=deathtouch; cast 7; t 0,1; pay 6; settle",
            "no_kw 1=deathtouch; pt 1=4/4",
        ),
        (
            "equipped creatures you control",
            &[KEMBA, LIGHTNING_GREAVES],
            "0B Kemba, Kha Enduring; 0B Grizzly Bears; 0B Lightning Greaves; 1B Grizzly Bears; libs Island*6",
            "chk pt 1=2/2; act 2; t 1; settle; chk pt 1=3/3; chk pt 3=2/2; act 2; t 0; settle",
            "pt 0=3/3; pt 1=2/2",
        ),
        (
            "each opponent is asked, and your own permanents aren't",
            &[SKITTISH_KAVU, DWARVEN_SONG],
            "0B Skittish Kavu; 0B Storm Crow; 2B Storm Crow; 0H Dwarven Song; 0B Mountain; libs Island*6",
            "chk pt 0=1/1; cast 3; t 2; pay 4; settle",
            "pt 0=2/2",
        ),
        (
            "what is said of the enchanted creature follows its tapping",
            &[SPECTRAL_CLOAK],
            "0B Llanowar Elves; 0H Spectral Cloak; 0B Island*2; libs Island*6",
            "cast 1; t 0; pay 2,3; settle; chk has_kw 0=shroud; mana 0; req",
            "no_kw 0=shroud",
        ),
        (
            "power counts creatures by a keyword",
            &[DAUTHI_WARLORD, DAUTHI_MERCENARY],
            "0B Dauthi Warlord; 1B Dauthi Mercenary; 0B Grizzly Bears; libs Island*6",
            "",
            "pt 0=2/1",
        ),
        (
            "a cost counts creatures by colour",
            &[KHALNI_HYDRA, DWARVEN_SONG],
            "0H Khalni Hydra; 0B Grizzly Bears; 0B Grizzly Bears; 0B Forest*6; 0H Dwarven Song; 0B Mountain; libs Island*6",
            "chk can_cast 0=Cast Khalni Hydra=0+G,G,G,G,G,G; cast 9; t 1; pay 10; settle",
            "can_cast 0=Cast Khalni Hydra=0+G,G,G,G,G,G,G",
        ),
        (
            "a type change waits on its creature being tapped",
            &[FUTURIST_OPERATIVE],
            "0B Futurist Operative; libs Island*6",
            "chk subtypes 0=Human,Ninja; atk 0->1; pass 1; chk subtypes 0=Human,Citizen; chk pt 0=1/1; recover; settle; to End",
            "life 1=39; pt 0=1/1",
        ),
        (
            "an enchanted permanent can't attack, and its abilities can't be used",
            &[PETRIFY],
            "0B Llanowar Elves; 0B Grizzly Bears; 0H Petrify; 0B Plains*2; libs Island*6",
            "chk can_mana 0=y; cast 2; t 0; pay 3,4; settle; chk can_mana 0=n; refuse 0->1; atk 1->1; to End",
            "life 1=38",
        ),
        (
            "permanent cards in your graveyard",
            &[CAVE_WURM],
            "0B Frilled Cave-Wurm; 1B Frilled Cave-Wurm; 0G Sol Ring*3; 0G Island; 1G Sol Ring*3; 1G Lightning Bolt; libs Island*6",
            "",
            "pt 0=4/5; pt 1=2/5",
        ),
    ]);
}
