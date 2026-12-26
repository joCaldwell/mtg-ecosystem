//! CR 400.7, 514.2, 614.4–6, 616.1, 700.4, 903.9a: installed die-exile move replacements, blink, commander, sacrifice.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const MAGMA_SPRAY: &str = record!("fe16f1ab-58b4-4452-abe4-cbd9addd348f");
const DRAGONFIRE: &str = record!("d14f313c-fea6-49c4-8197-5b74ee584a6b");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const LIFES_LEGACY: &str = record!("cb7baa46-7963-4d45-9a6e-e3c34db3c0e6");
const MAYHEM_DEVIL: &str = record!("4709f11c-aef8-45ac-b2bf-e640c568dfac");
const BLOOD_ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");

fn replacement(g: &Game) -> Option<VisibleEffect> {
    let mut rows = g
        .observe_seat(0)
        .view
        .effects
        .into_iter()
        .filter(|r| r.kind == VisibleEffectKind::Other && r.text.contains("instead"));
    let row = rows.next();
    assert!(rows.next().is_none());
    row
}

#[test]
fn installed_move_replacements_exile_lethal_commander_sacrifice_and_track_incarnation() {
    // Lethal creature (Magma Spray) & zero-loyalty planeswalker (Scorching Dragonfire) are exiled with exact handle provenance.
    for (cards, board, script) in [
        (
            &[MAGMA_SPRAY][..],
            "any; 0H Magma Spray; 1B Grizzly Bears; 0B Mountain",
            "play 0 t=1 pay=2 check",
        ),
        (
            &[DRAGONFIRE, JACE],
            "any; 0H Scorching Dragonfire; 1B Jace Beleren; 0B Mountain*2",
            "play 0 t=1 pay=2..=3 check",
        ),
    ] {
        let mut g = setup(cards, board);
        let _announced = g.handle_for(PlayerId(0), g.obj(1)).unwrap();
        exec(&mut g, script);
        check(&g, "zone 1=E");
        assert!(replacement(&g).is_none());
    }

    // Commander exiled by Magma Spray prompts CommanderReturn with destination Exile -> returns to Command zone.
    let mut g = setup(
        &[MAGMA_SPRAY],
        "any; 0H Magma Spray; 1B! Isamaru, Hound of Konda; 0B Mountain",
    );
    exec(&mut g, "play 0 t=1 pay=2 prio; choice");
    assert!(matches!(
        g.req(),
        Decision {
            player: PlayerId(1),
            reason: Reason::CommanderReturn {
                destination: Zone::Exile,
                ..
            },
            ..
        }
    ));
    exec(
        &mut g,
        "chk zone 1=E; recover; flag cmd; req; recover; chk zone 1=C1",
    );

    // Blink makes a new object, so the replacement is spent and leaves every view.
    let mut g = setup(
        &[MAGMA_SPRAY, FLICKER],
        "any; 0H Magma Spray; 0H Ghostly Flicker; 0B Colossal Dreadmaw; 0B Sol Ring; 0B Mountain; 0B Island*3",
    );
    let old = g.obj(2);
    exec(&mut g, "play 0 t=2 pay=4");
    assert_eq!(replacement(&g).unwrap().cards.len(), 1);
    exec(&mut g, "cast 1; t 2,3; pay 5..=7; settle; chk zone 2=B");
    assert!(g.obj(2) != old && replacement(&g).is_none());

    // Sacrifice cost redirected to exile: Mayhem Devil triggers, Blood Artist does not.
    let mut g = setup(
        &[MAGMA_SPRAY, LIFES_LEGACY, MAYHEM_DEVIL, BLOOD_ARTIST],
        "any; 0H Magma Spray; 0H Life's Legacy; 0B Colossal Dreadmaw; 0B Mayhem Devil; 0B Blood Artist; 0B Mountain; 0B Forest*2; libs Island*10",
    );
    exec(
        &mut g,
        "play 0 t=2 pay=5; cast 1; pay 6..=7; req; chk reason=0:SacrificeCost; recover; pickc 2; req; chk reason=Targets; chk zone 2=E; recover; t p1; settle",
    );
    let trigs: Vec<_> = g
        .trace()
        .diagnostics()
        .filter_map(|e| match e {
            Event::TriggerCollected { source, .. } => *source,
            _ => None,
        })
        .collect();
    assert!(trigs == [g.obj(3)] && replacement(&g).is_none());
}

#[test]
fn move_filters_and_private_library_top_permissions() {
    const FUTURE_SIGHT: &str = record!("93a0e938-b916-47ec-9803-369e885e253c");
    run_cases(&[
        (
            "CR 611.2c: opponent control is read at death, even after a control change",
            &[
                record!("5beb8d6e-d3c1-46a5-8516-d6bf66413cff"),
                record!("9d7624ea-ffff-470b-928b-bbac66ddbd1c"),
            ],
            "any; 0H Malicious Eclipse; 0B Grizzly Bears; 1B Grizzly Bears; 0B Colossal Dreadmaw; 0H Murder; 1H Act of Aggression; 0B Swamp*6; 1B Mountain*5",
            "play 0 pay=6..=8; pass; cast 5; hyb R,R; t 3; pay 12..=16; settle; chk ctrl 3=1; play 4 t=3 pay=9..=11",
            "zone 1=G0; zone 2=E; zone 3=E",
        ),
        (
            "CR 400.7: only the damaged incarnation dies into exile",
            &[record!("3a7fe095-8278-4b1d-bec4-19b35bdcdd1b"), FLICKER],
            "any; 0H Anger of the Gods; 0B Colossal Dreadmaw*2; 0B Sol Ring; 0H Ghostly Flicker; 0H Murder*2; 0B Mountain*3; 0B Island*3; 0B Swamp*6",
            "play 0 pay=7..=9; cast 4; t 2,3; pay 10..=12; settle; play 5 t=1 pay=13..=15; play 6 t=2 pay=16..=18",
            "zone 1=E; zone 2=G0",
        ),
        (
            "CR 401.5: look is private, independent of cast eligibility and suspended for a new top",
            &[record!("994bc16d-fdc6-475c-96df-beeb4d5aa03e")],
            "any; 0B Mystic Forge; 0L Sol Ring; 0L Grizzly Bears; 0B Forest*2",
            "chk private 0=1; chk can_cast 1=y; cast 1; req; restore; chk private 0=0; pay 3; settle",
            "private 0=1; can_cast 2=n; zone 1=B; known 0=0/0:1; known 1=0/",
        ),
        (
            "CR 601.2e-g: sacrificing the grantor ends look but preserves its chosen type for this cast",
            &[
                record!("b81eaa2f-0554-41c6-bdf6-d1cb73b8f56f"),
                record!("4d18bcba-a346-445e-a182-6cc30b7e066d"),
            ],
            "any; 0H Realmwalker; 0L Grizzly Bears; 0L Island; 0B Ashnod's Altar; 0B Forest*4",
            "play 0 pay=4..=6 prio; choice; ctype Bear; settle; cast 1; mana 3; pickc 0; req; restore; pay 7; restore; settle",
            "zone 0=G0; zone 1=B; private 0=0",
        ),
        (
            "CR 305.1, 401.5: reveal only your top and play both lands and spells from there",
            &[FUTURE_SIGHT],
            "any; 0B Future Sight; 0L Forest; 0L Grizzly Bears; 0L Island; 0B Forest*2; 1L Mountain",
            "chk known 1=0/0:1; chk can_land 1=y; chk can_land 3=n; land 1; req; chk known 1=0/0:1; chk can_cast 2=Cast Grizzly Bears from the top of your library=1+G; cast 2; req; chk known 1=0/; pay 4..=5; settle",
            "zone 1=B; zone 2=B; can_land 3=n; lib_order 0=3; known 0=0/0:1; known 1=0/0:1",
        ),
        (
            "CR 305.2, 611.3a: play a land from your graveyard; a conditional top permission is read live",
            &[
                record!("109cdefd-e8cc-4ac7-b6ba-2cfdef8d780f"),
                record!("aece819e-3678-48bc-9677-d06ebfa58b4e"),
            ],
            "any; 0B Icetill Explorer; 0B Verge Rangers; 0G Forest; 0L Forest*2; 0B Forest; 1B Mountain*2",
            "chk can_land 2=Play Forest from your graveyard=-; chk can_land 3=Play Forest from the top of your library=-; land 2; req; settle",
            "zone 2=B; zone 3=G0; can_land 3=y; can_land 4=n",
        ),
        (
            "CR 401.2, 613.1f: removing the reveal ability hides the next top after a draw",
            &[
                record!("2ac4aca3-d5d6-4027-9f09-8b5f20e2438b"),
                record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67"),
                record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4"),
            ],
            "any; 1B Wizened Snitches; 0H Turn to Frog; 0H Think Twice; 0B Island*4; 0L Forest; 0L Mountain; 1L Island",
            "chk known 1=0/0:1,1:1,2:1,3:1; play 1 t=0 pay=3,4; play 2 pay=5,6; recover",
            "zone 7=H0; lib_order 0=8; known 1=0/",
        ),
        (
            "CR 401.5: only the changed top stays hidden through payment and restore",
            &[
                FUTURE_SIGHT,
                record!("2ac4aca3-d5d6-4027-9f09-8b5f20e2438b"),
            ],
            "any; 1B Wizened Snitches; 0B Future Sight; 0L Grizzly Bears; 0L Island; 1L Mountain; 0B Forest*2",
            "cast 2; mana 5; req; leaves; restore; chk known 1=0/1:1,2:1,3:1; chk known 0=0/1:1,2:1,3:1; pay 6; settle",
            "zone 2=B; lib_order 0=3; known 0=0/0:1,1:1,2:1,3:1; known 1=0/0:1,1:1,2:1,3:1",
        ),
        (
            "CR 702.37c, 708.4: evaluate the colorless face-down spell for the top-card permission",
            &[
                record!("994bc16d-fdc6-475c-96df-beeb4d5aa03e"),
                record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894"),
                record!("95e66851-7aff-4559-91b4-6b8a95c6e1f8"),
            ],
            "any; profile=face-down; 0B Mystic Forge; 0L Thelonite Hermit; 0L Island; 0B Forest*3; 0B Vega, the Watcher; 0L Forest",
            "chk can_cast 1=n; chk can_cast_down 1=y; cast_down 1; req; restore; chk private 0=0; pay 3..=5; restore; settle",
            "zone 1=B; face_down 1=y; pt 1=2/2; zone 2=H0; private 0=1",
        ),
    ]);
}

/// CR 611.2a, 614.1a: replacement effects a resolving spell or ability
/// creates for a time.
#[test]
fn created_replacements_last_as_long_as_stated() {
    const WHIP: &str = record!("53987a39-c18c-4c13-b1ea-fd1b2a369f9e");
    const WHIP_BOARD: &str = "any; 0B Whip of Erebos; 0G Grizzly Bears; 0H Unsummon; 0B Swamp*4; 0B Island; libs Island*5";
    run_cases(&[
        (
            "CR 614.6: the returned creature is exiled wherever it would go",
            &[WHIP],
            WHIP_BOARD,
            "use 0 t=1 pay=3..=6; settle; chk zone 1=B; chk has_kw 1=Haste; restore; play 2 t=1 pay=7",
            "zone 1=E; zone 2=G0",
        ),
        (
            "CR 702.26d: phasing out ends nothing, so it is still exiled once it is back",
            &[WHIP, record!("82506e51-3fe1-446f-83c9-69e67583cefc")],
            "any; 0B Whip of Erebos; 0G Grizzly Bears; 0H Unsummon; 0B Swamp*4; 0B Island*2; 0H Slip Out the Back; libs Island*9",
            "use 0 t=1 pay=3..=6; settle; play 9 t=1 pay=8; settle; chk phased 1=y; next_turn; to_turn 0; chk phased 1=n; play 2 t=1 pay=7",
            "zone 1=E",
        ),
        (
            "CR 603.7c: the delayed exile follows the same creature",
            &[WHIP],
            WHIP_BOARD,
            "use 0 t=1 pay=3..=6; settle; to End; settle",
            "zone 1=E",
        ),
        (
            "CR 305.1, 614.6: lands and spells from your graveyard; your cards are exiled, others' are not",
            &[record!("322f0459-f394-44f0-977b-55fd0cbe0712")],
            "any; 0H Yawgmoth's Will; 0G Forest; 0G Lightning Bolt; 1B Grizzly Bears; 0B Swamp*3; 0B Mountain; libs Island*5",
            "play 0 pay=4..=6; settle; chk zone 0=E; land 1; req; restore; cast 2; t 3; pay 7; settle",
            "zone 1=B; zone 2=E; zone 3=G1",
        ),
        (
            "CR 120.4b, 500.7: damage to that player and their permanents, until your next turn",
            &[record!("585eb5bc-5a3d-44d8-b593-1ff0d67f96a7")],
            "any; 0B Lightning, Army of One; 0H Lightning Bolt*4; 1B Colossal Dreadmaw; 2B Colossal Dreadmaw; 0B Mountain*4; libs Island*9",
            "atk 0->1; blk -; to Main2; chk life 1=37; play 1 t=p1 pay=7; chk life 1=31; play 2 t=6 pay=8; chk dmg 6=3; next_turn; pass 3; play 3 t=5 pay=9; chk zone 5=G1; to_turn 0; play 4 t=p1 pay=10",
            "life 1=28",
        ),
        (
            "CR 614.11, 615.8: only the next draw is replaced",
            &[
                record!("f1fad5ab-d087-4912-b1b9-42733fa34707"),
                record!("36cd2364-d113-47d1-b2c4-b088d9eb88dd"),
            ],
            "any; 0B Words of Worship; 0B Plains; 0B Island; 0H Brainstorm; libs Island*9",
            "use 0 pay=1; settle; cast 3; pay 2; choice",
            "life 0=45; hand 0=2",
        ),
    ]);
}

#[test]
fn creatures_that_were_not_cast_are_exiled_instead_of_entering() {
    const PRIEST: &str = record!("8a76a9b9-3127-45fe-b20f-a8f643276281");
    const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
    run_cases(&[
        (
            "CR 601.2a, 614.12: a cast creature enters, a returned one is exiled",
            &[PRIEST, REANIMATE],
            "any; 0B Containment Priest; 0H Reanimate; 0H Grizzly Bears; 0G Grizzly Bears; 0B Swamp; 0B Forest*2; libs Island*5",
            "play 2 pay=5,6; settle; play 1 t=3 pay=4; settle",
            "zone 2=B; zone 3=E; life 0=38",
        ),
        (
            "CR 616.1c: it becomes a copy first, so what it copies is what would enter",
            &[
                PRIEST,
                record!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f"),
                record!("87bc0b1f-49ef-4c06-9049-2c148b467882"),
                record!("46779609-4fa7-4fd2-b5b4-7d4d749339e6"),
            ],
            "any; 0B Containment Priest; 0H Flicker; 0B Copy Enchantment; 0B Courser of Kruphix; 0B Plains*2; libs Island*5",
            "cast 1; t 2; pay 4,5; choice; pick 0; settle",
            "zone 2=E",
        ),
        (
            "CR 611.2c: made for the turn, it reads each creature as it would enter",
            &[record!("808d5a67-8c38-42f5-9413-8771d8b4ae38"), REANIMATE],
            "any; 0B Mistcaller; 0H Reanimate; 0G Grizzly Bears; 0B Swamp; libs Island*5",
            "use 0; settle; play 1 t=2 pay=3; settle",
            "zone 0=G0; zone 2=E",
        ),
    ]);
}

#[test]
fn cards_an_opponent_makes_you_discard_enter_instead() {
    const DODECAPOD: &str = record!("2c189e3b-90d3-49b4-bebe-a4f14c8a275b");
    const BALOTH: &str = record!("ee2ab1ab-be1e-4e56-99f2-7784f7350b41");
    const HYMN: &str = record!("992d9a72-d34d-47d7-96fb-37f0efb515ef");
    run_cases(&[
        (
            "CR 122.6, 614.12, 701.9c: they enter at once, with their counters",
            &[DODECAPOD, BALOTH, HYMN],
            "any; 0H Hymn to Tourach; 1H Dodecapod; 1H Obstinate Baloth; 0B Swamp*2; libs Island*5",
            "play 0 t=p1 pay=3,4; settle",
            "zone 1=B; zone 2=B; ctrl 1=1; ctr 1:+1/+1=2; life 1=44; gy 1=0",
        ),
        (
            "CR 609.1: your own spell discards yours as usual",
            &[BALOTH, record!("08becc07-28bc-4a2f-a6b0-28a2998d2f50")],
            "any; 0H Windfall; 0H Obstinate Baloth; 1H Obstinate Baloth; 0B Island*3; libs Island*5",
            "play 0 pay=3..=5; settle",
            "zone 1=G0; zone 2=B; life 0=40; life 1=44",
        ),
        (
            "CR 616.1: its owner picks",
            &[
                DODECAPOD,
                BALOTH,
                HYMN,
                record!("087f9ad7-e74f-40e2-8102-1ed2925d0418"),
            ],
            "any; 2B Rest in Peace; 0H Hymn to Tourach; 1H Dodecapod; 0B Swamp*2; libs Island*5",
            "cast 1; t p1; pay 3,4; choice; pick 1; settle",
            "zone 2=B; ctr 2:+1/+1=2",
        ),
        (
            "CR 616.2: put onto the battlefield, it wasn't cast",
            &[
                BALOTH,
                HYMN,
                record!("8a76a9b9-3127-45fe-b20f-a8f643276281"),
            ],
            "any; 2B Containment Priest; 0H Hymn to Tourach; 1H Obstinate Baloth; 0B Swamp*2; libs Island*5",
            "play 1 t=p1 pay=3,4; settle",
            "zone 2=E; life 1=40",
        ),
    ]);
}
