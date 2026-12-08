//! Statics that reach spells and cards off the battlefield (CAP-61 cell 2).
//! "The same is true for … spells you control and … cards you own that
//! aren't on the battlefield" applies a layer-4 effect to each object in that
//! zone (CR 109.2a-b, 611.3a, 613.1d), so a spell is an artifact spell as it
//! is cast (CR 601.2f, 601.3e) and a card in a graveyard is every creature
//! type. The effect ends when its source leaves (CR 611.3b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! fixture {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Creatures you control are artifacts in addition to their other types.
/// The same is true for creature spells you control and creature cards you
/// own that aren't on the battlefield. Whenever you cast an artifact spell,
/// you lose 1 life and create a 2/2 black Necron Warrior artifact creature
/// token."
const BIOTRANSFERENCE: &str = fixture!("5443557e-440f-4fdd-a29b-7740d7cec085");
/// "Creatures you control are every creature type. The same is true for
/// creature spells you control and creature cards you own that aren't on the
/// battlefield."
const MASKWOOD_NEXUS: &str = fixture!("9b2cdbed-c733-409b-b0e4-2c8960c25111");
/// "Nonland permanents you control are artifacts in addition to their other
/// types. The same is true for permanent spells you control and nonland
/// permanent cards you own that aren't on the battlefield."
const ENCROACHING_MYCOSYNTH: &str = fixture!("1f0bb053-4967-4289-b2b1-f6309f2eca7d");
/// "Artifact spells you cast cost {1} less to cast."
const ETHERIUM_SCULPTOR: &str = fixture!("96b87445-6362-4a17-91b2-cbf203fd03fd");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn is(g: &Game, card: u32, kind: CardKind) -> bool {
    g.characteristics(object(g, card)).unwrap().has_type(kind)
}

fn goblin(g: &Game, card: u32) -> bool {
    g.characteristics(object(g, card))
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
    let setup = board(&[
        BIOTRANSFERENCE,
        MASKWOOD_NEXUS,
        ETHERIUM_SCULPTOR,
        DISENCHANT,
    ])
    .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
    .card("Grizzly Bears", 1, 1, Zone::Graveyard { owner: P1 });
    let mut g = with(
        setup,
        &[
            ("Biotransference", 0, false),
            ("Maskwood Nexus", 0, false),
            ("Etherium Sculptor", 0, false),
            ("Grizzly Bears", 0, true),
            ("Lightning Bolt", 0, true),
            ("Disenchant", 0, true),
            ("Forest", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    for (card, artifact, every_type) in [(0, true, true), (1, false, false), (5, true, true)] {
        assert_eq!(is(&g, card, CardKind::Artifact), artifact, "card {card}");
        assert_eq!(goblin(&g, card), every_type, "card {card}");
    }
    assert!(!is(&g, 6, CardKind::Artifact));

    Driver::cast(&mut g, CardId(5));
    Driver::pay(&mut g, &[8]);
    assert!(is(&g, 5, CardKind::Artifact) && goblin(&g, 5));
    settle(&mut g, &[]);
    assert_eq!(g.state.rules.players[0].life, 39.into());
    assert!(g.state.rules.objects.values().any(|o| {
        o.zone == Zone::Battlefield
            && g.characteristics(o.id)
                .unwrap()
                .subtypes
                .iter()
                .any(|s| s == "Necron")
    }));

    let biotransference = object(&g, 2);
    cast_on(&mut g, 7, &[target(biotransference)], &[9, 10]);
    assert!(!is(&g, 0, CardKind::Artifact) && goblin(&g, 0));

    let setup = board(&[ENCROACHING_MYCOSYNTH]);
    let mut g = with(
        setup,
        &[
            ("Encroaching Mycosynth", 0, false),
            ("Glorious Anthem", 0, true),
            ("Lightning Bolt", 0, true),
            ("Forest", 0, true),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
        ],
    );
    for (card, artifact) in [(1, true), (2, false), (3, false)] {
        assert_eq!(is(&g, card, CardKind::Artifact), artifact, "card {card}");
    }
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[4, 5, 6]);
    assert!(is(&g, 1, CardKind::Artifact));
    settle(&mut g, &[]);
    assert!(is(&g, 1, CardKind::Artifact));
}
