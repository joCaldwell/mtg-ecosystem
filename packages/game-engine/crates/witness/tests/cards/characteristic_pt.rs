//! Characteristic-defining power and toughness (CR 208.2a, 604.3, 613.4a-c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_witness::{check, exec, record, run_cases, setup};

const TARMOGOYF: &str = record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd");
const GODHEAD_OF_AWE: &str = record!("1ed5751a-4b45-4cd2-b19c-ac84508de4f8");
const NISHOBA_BRAWLER: &str = record!("c501e577-5137-4dd6-b923-95408b78258a");

#[test]
fn characteristic_defining_power_and_toughness() {
    let mut g = setup(
        &[TARMOGOYF],
        "any; 0B Tarmogoyf; 0B Glorious Anthem; 1B Grizzly Bears; 0H Lightning Bolt; 0B Mountain",
    );
    check(&g, "pt 0=1/2");
    exec(&mut g, "play 3 t=2 pay=4 prio");
    check(&g, "pt 0=1/2; stack=1");
    exec(&mut g, "settle");
    check(&g, "zone 2=G1; zone 3=G0; pt 0=3/4");

    run_cases(&[
        (
            "domain counts distinct basic land types among your lands",
            &[NISHOBA_BRAWLER],
            "any; 0B Nishoba Brawler; 0B Forest*2; 0B Island; 0B Yavimaya Coast; 1B Mountain",
            "",
            "pt 0=2/3",
        ),
        (
            "base setter overrides the CDA before the anthem",
            &[TARMOGOYF, GODHEAD_OF_AWE],
            "any; 0B Tarmogoyf; 1B Godhead of Awe; 0B Glorious Anthem; 1G Grizzly Bears; 1G Lightning Bolt",
            "",
            "pt 0=2/2",
        ),
        (
            "without the base setter the anthem adds to the CDA",
            &[TARMOGOYF],
            "any; 0B Tarmogoyf; 0B Glorious Anthem; 1G Grizzly Bears; 1G Lightning Bolt",
            "",
            "pt 0=3/4",
        ),
    ]);
}
