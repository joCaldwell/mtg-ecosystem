//! Characteristic-defining power and toughness (CR 208.2a, 604.3, 613.4a-c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_witness::{check, exec, record, run_cases, setup};

const TARMOGOYF: &str = record!("45900b2f-f6a9-4c42-9642-008f3c1cf6dd");
const GODHEAD_OF_AWE: &str = record!("1ed5751a-4b45-4cd2-b19c-ac84508de4f8");
const NISHOBA_BRAWLER: &str = record!("c501e577-5137-4dd6-b923-95408b78258a");
const INVERSION_BEHEMOTH: &str = record!("fedcb737-723b-4a38-b86c-dad6ac7bec7b");
const GRIXIS_CHARM: &str = record!("387ae7be-1cb5-4ae8-bb63-edf4941945a9");
const PERDITION: &str = record!(witness_only "0cdece2a-0bdf-4e6d-9ddc-4a8d58b2ec29");
pub(super) const REDEMPTION: &str = record!(witness_only "1372dd15-cdb9-470c-b3e8-3423697e46e8");
const EVRA: &str = record!(witness_only "cf4b538d-7115-406d-94bf-bfa25197b6ef");
const SOUL: &str = record!(witness_only "4d211447-9f18-4d23-8f19-cdf6ad3c68ba");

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
            "a switch applies after a later pump and ends at cleanup (CR 613.4d)",
            &[INVERSION_BEHEMOTH, GRIXIS_CHARM],
            "0B Inversion Behemoth; 0H Grixis Charm; 0B Island; 0B Swamp; 0B Mountain; libs Island*2",
            "choice; t 0; settle; chk pt 0=9/2; cast 1; mode 2; pay 2..=4; settle; chk pt 0=9/4; next_turn",
            "pt 0=2/9",
        ),
    ]);
}

/// CR 119.5, 208.3, 604.3, 613.4b, 701.12a, 701.12g: a life total against a
/// creature's power or toughness, and a creature that is always as big as it.
#[test]
fn life_totals_as_power_and_toughness() {
    let agony_warp = record!("377c217b-ddad-4e1a-9122-f347113d3dfa");
    let enchantmentize = record!("c1ad6624-ec54-48ce-b874-528a62e593a9");
    let marble_chalice = record!("236f318e-9bd1-4eb0-8b19-af015b3a74ea");
    run_cases(&[
        (
            "the exchange lasts through every turn and can be made again",
            &[PERDITION],
            "0B Tree of Perdition; libs Forest*6",
            "act 0; t p1; settle; restore; chk life 1=13; chk pt 0=0/40; next_turn; chk pt 0=0/40; next_turn; chk pt 0=0/40; next_turn; chk pt 0=0/40; \
             next_turn; to Main; restore; chk pt 0=0/40; act 0; t p1; settle",
            "life 1=40; pt 0=0/13; life 0=40",
        ),
        (
            "a permanent that stopped being a creature exchanges nothing",
            &[PERDITION, enchantmentize],
            "any; 0B Tree of Perdition; 0H Enchantmentize; 0B Island*4; libs Forest*6",
            "play 1 t=0 pay=2..=5 check; act 0; t p1; settle",
            "life 1=40; no_pt 0=y; tap 0=y",
        ),
        (
            "your life total becomes a negative power",
            &[EVRA, agony_warp],
            "any; 0B Evra, Halcyon Witness; 0H Agony Warp*2; 0B Island*2; 0B Swamp*2; 0B Plains*4; 1B Colossal Dreadmaw; libs Forest*6",
            "cast 1; t 0,11; pay 3,5; settle; cast 2; t 0,11; pay 4,6; settle; chk pt 0=-2/4; act 0; pay 7..=10; settle",
            "life 0=-2; live 0=n; live 1=y",
        ),
        (
            "a creature as big as your life total follows it",
            &[SOUL, marble_chalice],
            "any; 0B Soul of Eternity; 0B Marble Chalice; 1B Soul of Eternity; libs Forest*6",
            "chk pt 0=40/40; act 1; settle",
            "life 0=41; pt 0=41/41; pt 2=40/40",
        ),
    ]);
}
