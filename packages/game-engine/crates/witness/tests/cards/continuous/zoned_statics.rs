//! Statics that reach spells and cards off the battlefield (CAP-61 cell 2).
//! "The same is true for … spells you control and … cards you own that
//! aren't on the battlefield" applies a layer-4 effect to each object in that
//! zone (CR 109.2a-b, 611.3a, 613.1d), so a spell is an artifact spell as it
//! is cast (CR 601.2f, 601.3e) and a card in a graveyard is every creature
//! type. The effect ends when its source leaves (CR 611.3b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec};

use mtg_witness::record as fixture;

const BIOTRANSFERENCE: &str = fixture!("5443557e-440f-4fdd-a29b-7740d7cec085");
const MASKWOOD_NEXUS: &str = fixture!("9b2cdbed-c733-409b-b0e4-2c8960c25111");
const ENCROACHING_MYCOSYNTH: &str = fixture!("1f0bb053-4967-4289-b2b1-f6309f2eca7d");
const ETHERIUM_SCULPTOR: &str = fixture!("96b87445-6362-4a17-91b2-cbf203fd03fd");

fn is(g: &Game, card: u32, kind: CardKind) -> bool {
    g.characteristics(g.obj(card)).unwrap().has_type(kind)
}

fn goblin(g: &Game, card: u32) -> bool {
    g.characteristics(g.obj(card))
        .unwrap()
        .has_subtype("Goblin")
}

/// Biotransference and Maskwood Nexus reach P0's creature cards in hand and
/// graveyard but not P1's or a noncreature card. A creature spell is an
/// artifact spell as it is cast, so Etherium Sculptor reduces it and
/// Biotransference's cast trigger fires. Once Biotransference leaves, a
/// card is no longer an artifact. Encroaching Mycosynth reaches a permanent
/// spell and a nonland permanent card, not an instant or a land.
#[test]
fn zoned_statics_reach_spells_and_cards_off_the_battlefield() {
    let mut g = setup(
        &[
            BIOTRANSFERENCE,
            MASKWOOD_NEXUS,
            ETHERIUM_SCULPTOR,
            DISENCHANT,
        ],
        "0G Grizzly Bears; 1G Grizzly Bears; 0B Biotransference; 0B Maskwood Nexus; 0B Etherium Sculptor; \
         0H Grizzly Bears; 0H Lightning Bolt; 0H Disenchant; 0B Forest; 0B Plains*2; libs Forest*6",
    );
    for (card, artifact, every_type) in [(0, true, true), (1, false, false), (5, true, true)] {
        assert_eq!(is(&g, card, CardKind::Artifact), artifact, "card {card}");
        assert_eq!(goblin(&g, card), every_type, "card {card}");
    }
    assert!(!is(&g, 6, CardKind::Artifact));

    exec(&mut g, "cast 5; pay 8");
    assert!(is(&g, 5, CardKind::Artifact) && goblin(&g, 5));
    exec(&mut g, "settle");
    check(&g, "life 0=39");
    assert!(g.state.rules.objects.values().any(|o| {
        o.zone == Zone::Battlefield
            && g.characteristics(o.id)
                .unwrap()
                .subtypes
                .iter()
                .any(|s| s == "Necron")
    }));

    exec(&mut g, "play 7 t=2 pay=9,10 check");
    assert!(!is(&g, 0, CardKind::Artifact) && goblin(&g, 0));

    let mut g = setup(
        &[ENCROACHING_MYCOSYNTH],
        "0B Encroaching Mycosynth; 0H Glorious Anthem; 0H Lightning Bolt; 0H Forest; 0B Plains*3; libs Forest*6",
    );
    for (card, artifact) in [(1, true), (2, false), (3, false)] {
        assert_eq!(is(&g, card, CardKind::Artifact), artifact, "card {card}");
    }
    exec(&mut g, "cast 1; pay 4,5,6");
    assert!(is(&g, 1, CardKind::Artifact));
    exec(&mut g, "settle");
    assert!(is(&g, 1, CardKind::Artifact));
}
