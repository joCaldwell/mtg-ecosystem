//! CR 400.7d, 603.4, 607.2i, 702.33c-e, 702.157, 707.2, 707.10: own-entry intervening condition reads completing spell.
use mtg_witness::{record, run_cases};

const RELIC: &str = record!("eb44b65d-6b56-4f20-a4fb-c5dd147a54c4");
const JIN: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
const WOODREADERS: &str = record!("a4555bd2-be42-442a-8ead-3398318e91c5");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const GARY: &str = record!("d9af0da0-5e10-40c5-afb2-3f44c016b927");
const MARSHALS_ANTHEM: &str = record!("41fb2b0e-d0a0-4e47-a6f3-fc9860ade65a");
const BATROC: &str = record!("ebbea7a7-c990-43fa-8f67-a5da17fbbb10");
const MOGIS: &str = record!("7a8bfc6b-0a24-42ad-a2c5-ac8d29d4c1b9");

#[test]
fn linked_entry_payments_copies_and_reanimation() {
    run_cases(&[
        (
            "mogis's marauder devotion target bound holds after nighthawk dies",
            &[MOGIS],
            "0H Mogis's Marauder; 0H Lightning Bolt; 0B Swamp*3; 0B Mountain; 0B Vampire Nighthawk; 1B Grizzly Bears",
            "cast 0; pay 2..=4; to_choice; t 0,7; cast 1; t 6; pay 5; settle_stack",
            "has_kw 0=haste; has_kw 7=haste; zone 6=G0",
        ),
        (
            "gary clone squad paid creates two token copies even after swords exiles original",
            &[GARY, record!("b1544f21-7e98-461b-aed5-e748b0168c52")],
            "any; 0H Gary Clone; 0H Swords to Plowshares; 0B Plains*7",
            "cast 0; add_cost squad,squad; pay 2..=7; pass 4; req; cast 1; t 0; pay 8; settle_stack",
            "zone 0=E; tok 0:Gary Clone=2; stack=0",
        ),
        (
            "marshal's anthem multikicker caps graveyard targets to kick count",
            &[MARSHALS_ANTHEM],
            "0H Marshal's Anthem; 0B Plains*8; 0G Grizzly Bears; 0G Storm Crow; 0G Isamaru, Hound of Konda",
            "cast 0; add_cost kicker,kicker; pay 1..=8; to_choice; t 9,10; settle_stack",
            "zone 9=B; zone 10=B; zone 11=G0",
        ),
        (
            "CR 603.3d: unkicked marshal's anthem has no target to choose, and its trigger still resolves",
            &[MARSHALS_ANTHEM],
            "0H Marshal's Anthem; 0B Plains*4; 0G Grizzly Bears",
            "cast 0; add_cost -; pay 1..=4; pass 4; req; chk reason=0:Priority; chk stack=1; recover; settle_stack",
            "zone 0=B; zone 5=G0",
        ),
        (
            "batroc kicked twice deals his power with the counters to each of two targets",
            &[BATROC],
            "any; 0H Batroc the Leaper; 0B Mountain*6; 1B Vampire Nighthawk; libs Island*2",
            "cast 0; add_cost kicker,kicker; pay 1..=6; to_choice; chk offer_slot 0=0..2; t p1,7; recover; settle",
            "pt 0=4/4; life 1=36; zone 7=G1",
        ),
        (
            "CR 603.3d: unkicked batroc has no target to choose and deals no damage",
            &[BATROC],
            "any; 0H Batroc the Leaper; 0B Mountain*2; 1B Grizzly Bears; libs Island*2",
            "cast 0; add_cost -; pay 1,2; pass 4; req; chk reason=0:Priority; recover; settle",
            "pt 0=2/2; life 1=40; zone 3=B",
        ),
        (
            "jin-gitaxias copying kicked skyclave relic creates tapped token copies for both",
            &[RELIC, JIN],
            "any; 0H Skyclave Relic; 0B Jin-Gitaxias, Progress Tyrant; 0B Island*6; libs Island*20",
            "cast 0; add_cost kicker; req; pay 2..=7; settle; recover",
            "tok 0=5",
        ),
        (
            "reanimated citanul woodreaders was not kicked and draws nothing",
            &[WOODREADERS, REANIMATE],
            "any; 0G Citanul Woodreaders; 0H Reanimate; 0B Swamp; libs Island*20",
            "play 1 t=0 pay=2 prio; settle_order; recover",
            "zone 0=B; hand 0=0",
        ),
        (
            "coruscation mage's offspring is a 1/1 copy",
            &[record!("88bb91b5-2ccd-4ce9-8cd4-e54d63c12abf")],
            "0H Coruscation Mage; 0B Mountain*4",
            "cast 0; add_cost offspring; pay 1..=4; settle_stack; recover",
            "pt 0=2/2; tok 0:Coruscation Mage=1; pt T0=1/1",
        ),
        (
            "ruthless radrat squads twice from nine cards, never a third time",
            &[record!("344671d1-8abf-4be1-93c9-ef917e88e6c9")],
            "0H Ruthless Radrat; 0B Swamp*3; 0G Grizzly Bears*9",
            "cast 0; chk offer_slot 0=0..2; add_cost squad,squad; pay 1..=3; pickc 4..=11; recover; settle_stack",
            "tok 0:Ruthless Radrat=2; zone 4=E; zone 11=E; gy 0=1",
        ),
        (
            "thrill-kill disciple's squad takes mana and a discard each time",
            &[record!("7273118b-08af-41cd-a316-6bf61dc45b6c")],
            "0H Thrill-Kill Disciple; 0H Grizzly Bears*2; 0B Mountain*5",
            "cast 0; chk offer_slot 0=0..2; add_cost squad,squad; req; chk cost=4+R; pay 3..=7; pickc 1,2; settle_stack; recover",
            "tok 0:Thrill-Kill Disciple=2; gy 0=2",
        ),
    ]);
}

#[test]
fn an_entrant_is_given_something_or_goes_to_the_graveyard() {
    const MOX: &str = record!("f3c5978a-70fa-431f-933b-b954bd0db0ea");
    const VALE: &str = record!("01fc5bb3-ebd7-4ab4-8aef-2ece1e1d9b7c");
    run_cases(&[
        (
            "CR 614.12a: the discard comes first, and only a land card pays",
            &[MOX],
            "any; 0H Mox Diamond; 0H Forest; 0H Grizzly Bears",
            "cast 0; choice; chk prompt 0=Discard a land card?; chk offer_objs=1; restore; pickc 1; settle",
            "zone 0=B; zone 1=G0; zone 2=H0",
        ),
        (
            "CR 616.1: declined, its move to the graveyard is still open to other replacements",
            &[MOX, record!("087f9ad7-e74f-40e2-8102-1ed2925d0418")],
            "any; 0H Mox Diamond; 0H Forest; 1B Rest in Peace",
            "cast 0; choice; opt n; settle",
            "zone 0=E; zone 1=H0",
        ),
        (
            "CR 614.12, 707.5: it is asked of what enters as a copy, which is asked only once",
            &[MOX, record!("6c85271c-c711-49b0-a72e-9e576c33714d")],
            "any; 0B Mox Diamond; 0H Sculpting Steel; 0H Forest; 0B Island*3",
            "cast 1; pay 3..=5; choice; pickc 0; choice; chk prompt 0=Discard a land card?; pickc 2; settle",
            "zone 1=B; zone 2=G0; mana_abils 1=W,U,B,R,G",
        ),
        (
            "CR 614.12a: a played land takes two of the untapped lands",
            &[VALE],
            "any; 0H Lotus Vale; 0B Forest*3",
            "land 0; choice; pickc 1,2; settle",
            "zone 0=B; zone 1=G0; zone 2=G0; zone 3=B",
        ),
        (
            "CR 609.3: too few lands are sacrificed all the same",
            &[VALE],
            "any; 0H Lotus Vale; 0B Forest",
            "land 0; settle",
            "zone 0=G0; zone 1=G0",
        ),
        (
            "CR 614.12: a token copy takes them too",
            &[VALE, record!("dd6601c6-810d-4883-89d2-5d31419fb1cc")],
            "any; 0B Lotus Vale; 0H Relm's Sketching; 0B Island*4; 0B Forest*2",
            "cast 1; t 0; pay 2..=5; choice; pickc 6,7; settle",
            "tok 0:Lotus Vale=1; zone 0=B; zone 6=G0; zone 7=G0",
        ),
        (
            "CR 303.4g: an Aura whose host is given up for another entrant stays where it is",
            &[
                VALE,
                record!("706ae742-1807-44b7-a4fa-f2e26f61519a"),
                record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6"),
                record!("2fbb6703-3517-4117-9ca4-45e90a6216ce"),
            ],
            "any; 0H Wild Growth; 0H Stone Rain; 0H Faith's Reward; 0B Lotus Vale; 0B Forest*4; 0B Mountain*3; 0B Plains*4",
            "play 0 t=3 pay=4; play 1 t=3 pay=8..=10; chk zone 0=G0; cast 2; pay 11..=14; choice; pickc 5; choice; pickc 5,6; settle",
            "zone 3=B; zone 5=G0; zone 0=G0",
        ),
        (
            "CR 303.4g: it stays too when what is given up made its host legal",
            &[
                VALE,
                record!("00d8efa6-a2d9-4249-8da7-b45173675329"),
                record!("8dd5f5af-d2d8-4356-8617-8381081b930c"),
                record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6"),
                record!("2fbb6703-3517-4117-9ca4-45e90a6216ce"),
            ],
            "any; 0H Utopia Sprawl; 0H Stone Rain; 0H Faith's Reward; 0B Lotus Vale; 0B Yavimaya, Cradle of Growth; 0B Plains*6; 0B Mountain*3; 0B Forest",
            "cast 0; t 3; pay 14; choice; col U; settle; cast 1; t 3; mana 11; col R; mana 12; col R; mana 13; col R; pay -; settle; chk zone 0=G0; cast 2; mana 7; col W; mana 8; col W; mana 9; col W; mana 10; col W; pay -; choice; pickc 5; choice; pickc 4,6; settle",
            "zone 3=B; zone 4=G0; zone 5=B; zone 0=G0",
        ),
    ]);
}
