//! Static protection grants: a fixed colour ("All creatures have protection
//! from red") and each member's own colours ("Each creature has protection
//! from each of its colors"). Both add the printed protection keyword, so
//! the one protection runtime applies them. CR 613.1f, 613.8a, 702.16b-e,
//! 704.5m-n.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::attached_statics::{equip_with, host};
use super::*;
use mtg_contracts::fixed_color_protection::KEYWORDS;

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

const ABSOLUTE_LAW: &str = fixture!("f4aa8391-34d5-4ad2-a981-9aa08f8229db");
const EARNEST_FELLOWSHIP: &str = fixture!("26f87a39-29ed-4649-b5d8-204f6a40a41d");
const GRACEBLADE_ARTISAN: &str = fixture!("2fa4e241-6b2f-4372-8bb6-a876e5ae7c50");
const BEQUEATHAL: &str = fixture!("2a9054ce-7276-4030-901a-cf6aa18f2b62");
const FIREBREATHING: &str = fixture!("8603bf74-faab-4910-8e45-0f2e3b318efb");
const LIGHTNING_SPEAR: &str = fixture!("2202faf1-5638-46bf-8bf4-91870b669717");
const OPALESCENCE: &str = fixture!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
const TURN_TO_FROG: &str = fixture!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");

use KeywordAbility::{
    ProtectionFromBlack as BLACK, ProtectionFromGreen as GREEN, ProtectionFromRed as RED,
    ProtectionFromWhite as WHITE,
};

/// The colour protections `id` has, in W, U, B, R, G order.
fn protection(g: &Game, id: ObjectId) -> Vec<KeywordAbility> {
    let has = keywords(g, id);
    KEYWORDS.into_iter().filter(|k| has.contains(k)).collect()
}

/// Whether Lightning Bolt (card `bolt`) may target `object`, read on a
/// fork so the game itself is unchanged.
fn bolt_may_target(g: &Game, bolt: u32, object: ObjectId) -> bool {
    let mut fork = g.fork();
    Driver::cast(&mut fork, CardId(bolt));
    let r = Driver::request(&mut fork, u64::MAX);
    assert!(matches!(r.reason, Reason::Targets { .. }));
    r.index(&Candidate::Object { object }).is_some()
}

fn pt(g: &Game, id: ObjectId) -> (Option<Quantity>, Option<Quantity>) {
    let c = g.characteristics(id).unwrap();
    (c.power, c.toughness)
}

// CR 702.16b-e, 704.5m-n: Absolute Law grants protection from red through
// the printed keyword. The red Aura goes to the graveyard and the red
// Equipment becomes unattached; red spells cannot target the creatures, red
// creatures cannot block them, and a red creature's combat damage to them
// is prevented. The green Aura stays, so Graceblade Artisan's count falls
// by one (CR 613.4c).
#[test]
fn absolute_law_grants_every_creature_protection_from_red() {
    let mut g = with(
        board(&[
            ABSOLUTE_LAW,
            GRACEBLADE_ARTISAN,
            BEQUEATHAL,
            FIREBREATHING,
            LIGHTNING_SPEAR,
        ])
        .seats(2),
        &[
            ("Graceblade Artisan", 0, false),
            ("Grizzly Bears", 0, false),
            ("Bequeathal", 0, true),
            ("Firebreathing", 0, true),
            ("Lightning Spear", 0, false),
            ("Absolute Law", 0, true),
            ("Lightning Bolt", 0, true),
            ("Kamahl, Pit Fighter", 1, false),
            ("Grizzly Bears", 1, false),
            ("Plains", 0, false),
            ("Forest", 0, false),
            ("Mountain", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Mountain", 0, false),
        ],
    );
    let [artisan, bears, spear, kamahl, theirs] = [0, 1, 4, 7, 8].map(|card| object(&g, card));
    // Lightning Spear's Equip is its second printed ability.
    equip_with(&mut g, spear, 1, artisan);
    cast_on(&mut g, 2, &[target(artisan)], &[10]);
    cast_on(&mut g, 3, &[target(artisan)], &[11]);
    assert_eq!(pt(&g, artisan), (Some(7.into()), Some(7.into())));
    assert!(bolt_may_target(&g, 6, artisan));
    assert!(protection(&g, kamahl).is_empty());

    cast_on(&mut g, 5, &[], &[12, 13]);
    for creature in [artisan, bears, kamahl, theirs] {
        assert_eq!(protection(&g, creature), [RED]);
        assert!(!bolt_may_target(&g, 6, creature));
    }
    assert_eq!(
        g.zone(object(&g, 3)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    assert_eq!(
        host(&g, object(&g, 2)),
        Some(AttachmentHost::Object(artisan))
    );
    assert_eq!(host(&g, spear), None);
    assert_eq!(g.zone(spear), Some(Zone::Battlefield));
    assert_eq!(pt(&g, artisan), (Some(4.into()), Some(5.into())));
    checked(&g);

    // A restored game has the same protection and P/T.
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for creature in [artisan, bears, kamahl, theirs] {
        assert_eq!(protection(&restored, creature), [RED]);
        assert_eq!(pt(&restored, creature), pt(&g, creature));
    }

    // Bolt still targets a player.
    cast_on(
        &mut g,
        6,
        &[TargetEntity::Player {
            player: PlayerId(1),
        }],
        &[14],
    );

    // CR 702.16e: a red creature cannot block a creature with protection
    // from red; a green one can.
    let r = blockers(&mut g, &[artisan]);
    assert!(!may_block(&r, kamahl, artisan));
    assert!(may_block(&r, theirs, artisan));
    g.respond(r.player, r.id, r.block(vec![])).unwrap();
    next_turn(&mut g);

    // CR 702.16c: Kamahl's combat damage to the blocking Bears is
    // prevented; the Bears' damage to Kamahl is not.
    for _ in 0..80 {
        if g.zone(kamahl) != Some(Zone::Battlefield) {
            break;
        }
        let r = Driver::request(&mut g, u64::MAX);
        let answer = match r.reason {
            Reason::Attackers => r.attack(vec![(kamahl, PlayerId(0))]),
            Reason::Blockers => r.block(vec![(bears, kamahl)]),
            Reason::Priority => mtg_witness::temporary::pass(&r),
            ref x => panic!("combat {x:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    assert_eq!(
        g.zone(object(&g, 7)),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
    assert_eq!(g.zone(bears), Some(Zone::Battlefield));
    assert_eq!(g.current(bears).unwrap().marked_damage, Quantity::zero());
    checked(&g);
}

// CR 105.2, 702.16a: each creature has protection from each of its own
// colours: one for a monocoloured creature, each colour of a multicoloured
// one and none for a colourless one, read again when a colour changes.
// CR 613.8a: once Opalescence makes Earnest Fellowship a creature, Turn to
// Frog's ability removal changes whether Fellowship's grant exists, so it
// applies first although Fellowship's timestamp is earlier, and every
// creature loses the grant until the turn ends.
#[test]
fn earnest_fellowship_grants_each_creature_protection_from_its_colors() {
    let mut g = with(
        board(&[
            EARNEST_FELLOWSHIP,
            GRACEBLADE_ARTISAN,
            CRIMSON_WISPS,
            OPALESCENCE,
            TURN_TO_FROG,
        ])
        .seats(2),
        &[
            ("Earnest Fellowship", 0, false),
            ("Graceblade Artisan", 1, false),
            ("Kamahl, Pit Fighter", 1, false),
            ("Yargle and Multani", 1, false),
            ("Darksteel Myr", 1, false),
            ("Grizzly Bears", 1, false),
            ("Crimson Wisps", 0, true),
            ("Lightning Bolt", 0, true),
            ("Opalescence", 0, true),
            ("Turn to Frog", 0, true),
            ("Mountain", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Plains", 0, false),
            ("Island", 0, false),
            ("Island", 0, false),
        ],
    );
    let [fellowship, artisan, kamahl, yargle, myr, bears] =
        [0, 1, 2, 3, 4, 5].map(|card| object(&g, card));
    let colors =
        |g: &Game| [fellowship, artisan, kamahl, yargle, myr, bears].map(|id| protection(g, id));
    let printed = || {
        [
            vec![],
            vec![WHITE],
            vec![RED],
            vec![BLACK, GREEN],
            vec![],
            vec![GREEN],
        ]
    };
    assert_eq!(colors(&g), printed());
    assert!(!bolt_may_target(&g, 7, kamahl));
    assert!(bolt_may_target(&g, 7, bears));
    assert!(bolt_may_target(&g, 7, myr));
    checked(&g);

    // CR 613.1e-f: Crimson Wisps makes the Bears red; their protection
    // follows the new colour.
    cast_on(&mut g, 6, &[target(bears)], &[10]);
    assert_eq!(protection(&g, bears), [RED]);
    assert!(!bolt_may_target(&g, 7, bears));

    // Opalescence makes Fellowship a white 2/2 creature, so it protects
    // itself too.
    cast_on(&mut g, 8, &[], &[11, 12, 13, 14]);
    assert_eq!(pt(&g, fellowship), (Some(2.into()), Some(2.into())));
    assert_eq!(protection(&g, fellowship), [WHITE]);
    checked(&g);

    cast_on(&mut g, 9, &[target(fellowship)], &[15, 16]);
    assert_eq!(colors(&g), [const { Vec::new() }; 6]);
    assert!(bolt_may_target(&g, 7, kamahl));
    checked(&g);

    // At cleanup Frog and Wisps end; the grant returns with the printed
    // colours and Fellowship, still a creature, protects itself again.
    next_turn(&mut g);
    let mut expected = printed();
    expected[0] = vec![WHITE];
    assert_eq!(colors(&g), expected);
    checked(&g);
}
