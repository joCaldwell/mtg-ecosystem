//! CR 109.2a–b, 601.2f, 611.3a–b, 613.1d: statics reaching spells and cards off the battlefield.
use super::*;
use mtg_witness::{exec, record as r7, setup};

const BIOTRANSFERENCE: &str = r7!("5443557e-440f-4fdd-a29b-7740d7cec085");
const MASKWOOD_NEXUS: &str = r7!("9b2cdbed-c733-409b-b0e4-2c8960c25111");
const ENCROACHING_MYCOSYNTH: &str = r7!("1f0bb053-4967-4289-b2b1-f6309f2eca7d");
const ETHERIUM_SCULPTOR: &str = r7!("96b87445-6362-4a17-91b2-cbf203fd03fd");

#[test]
fn zoned_statics_reach_spells_and_cards_off_the_battlefield() {
    let is_art = |g: &Game, c| {
        g.characteristics(g.obj(c))
            .unwrap()
            .has_type(CardKind::Artifact)
    };
    let is_gob = |g: &Game, c| g.characteristics(g.obj(c)).unwrap().has_subtype("Goblin");

    let mut g = setup(
        &[
            BIOTRANSFERENCE,
            MASKWOOD_NEXUS,
            ETHERIUM_SCULPTOR,
            DISENCHANT,
        ],
        "0G Grizzly Bears; 1G Grizzly Bears; 0B Biotransference; 0B Maskwood Nexus; 0B Etherium Sculptor; 0H Grizzly Bears; 0H Lightning Bolt; 0H Disenchant; 0B Forest; 0B Plains*2; libs Forest*6",
    );
    for (c, art, gob) in [(0, true, true), (1, false, false), (5, true, true)] {
        assert_eq!((is_art(&g, c), is_gob(&g, c)), (art, gob));
    }
    assert!(!is_art(&g, 6));
    exec(&mut g, "cast 5; pay 8");
    assert!(is_art(&g, 5) && is_gob(&g, 5));
    exec(&mut g, "settle; chk life 0=39");
    assert!(
        g.state
            .rules
            .objects
            .values()
            .any(|o| o.zone == Zone::Battlefield
                && g.characteristics(o.id).unwrap().has_subtype("Necron"))
    );
    exec(&mut g, "play 7 t=2 pay=9..=10 check");
    assert!(!is_art(&g, 0) && is_gob(&g, 0));

    let mut g = setup(
        &[ENCROACHING_MYCOSYNTH],
        "0B Encroaching Mycosynth; 0H Glorious Anthem; 0H Lightning Bolt; 0H Forest; 0B Plains*3; libs Forest*6",
    );
    assert!(is_art(&g, 1) && !is_art(&g, 2) && !is_art(&g, 3));
    exec(&mut g, "cast 1; pay 4..=6");
    assert!(is_art(&g, 1));
    exec(&mut g, "settle");
    assert!(is_art(&g, 1));
}
