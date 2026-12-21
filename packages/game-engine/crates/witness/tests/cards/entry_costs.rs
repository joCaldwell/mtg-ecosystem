//! CR 400.7d, 603.4, 607.2i, 702.33c-e, 702.157, 707.2, 707.10: own-entry intervening condition reads completing spell.
use mtg_witness::{record, run_cases};

const RELIC: &str = record!("eb44b65d-6b56-4f20-a4fb-c5dd147a54c4");
const JIN: &str = record!("f5daadc1-98ff-480a-82bb-fe7bfaa7b60e");
const WOODREADERS: &str = record!("a4555bd2-be42-442a-8ead-3398318e91c5");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const GARY: &str = record!("d9af0da0-5e10-40c5-afb2-3f44c016b927");
const MARSHALS_ANTHEM: &str = record!("41fb2b0e-d0a0-4e47-a6f3-fc9860ade65a");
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
    ]);
}
