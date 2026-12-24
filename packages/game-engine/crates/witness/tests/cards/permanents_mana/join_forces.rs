//! "Starting with you, each player may pay any amount of mana."
//! CR 107.3f, 608.2c, 608.2h, 800.4a.
use mtg_witness::{record, run_cases};

const AGLOW: &str = record!("b259f4e4-04a9-40e0-85e9-34b4b74ee388");
const VOYAGE: &str = record!("00f82f84-81a5-45e5-9c35-9d627a180950");

#[test]
fn every_player_may_add_to_the_total() {
    run_cases(&[
        (
            "CR 608.2h: a player who pays 0 still draws the others' total",
            &[AGLOW],
            "any; 0H Minds Aglow; 0B Island*3; 2B Island; libs Forest*8",
            "cast 0; pay 1; pass 4; chk reason=0:AnnounceX; x 2; pay 2,3; \
             chk reason=1:AnnounceX; x 0; chk reason=2:AnnounceX; restore; x 1; pay 4; \
             chk reason=3:AnnounceX; x 0; settle",
            "hand 0=3; hand 1=3; hand 2=3; hand 3=3; mana 0=-; mana 2=-",
        ),
        (
            "CR 608.2h: nothing paid is a total of 0",
            &[AGLOW],
            "any; 0H Minds Aglow; 0B Island; libs Forest*8",
            "cast 0; pay 1; pass 4; x 0; x 0; x 0; x 0; settle",
            "hand 0=0; hand 3=0; zone 0=G0",
        ),
        (
            "CR 800.4a: what a player paid counts after they leave, and so does \
             everyone after a player who leaves while paying",
            &[AGLOW],
            "any; 0H Minds Aglow; 0B Island*2; 1B Island; 2B Island; 3B Island; libs Forest*8",
            "cast 0; pay 1; pass 4; x 1; pay 2; x 1; pay 3; chk reason=2:AnnounceX; leaves; \
             x 1; req; leaves; concede 2; recover; chk reason=3:AnnounceX; concede 1; recover; \
             x 1; pay 5; settle",
            "hand 0=3; hand 3=3",
        ),
        (
            "CR 701.23a: each player searches for up to that many",
            &[VOYAGE],
            "any; 0H Collective Voyage; 0B Forest*2; 1B Forest; libs Forest*8",
            "cast 0; pay 1; pass 4; x 1; pay 2; x 1; pay 3; x 0; x 0; req; chk offer_slot 0=0..2; \
             leaves; pick 0,1; pick -; pick 0; pick -; settle",
            "lib 0=6; lib 1=8; lib 2=7; lib 3=8",
        ),
    ]);
}
