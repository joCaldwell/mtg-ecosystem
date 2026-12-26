//! CR 608.2c, 702.1c, 707.2: a sentence's parts each keep their own test, and
//! a copy keeps every printed exception, played through.
use mtg_witness::{record, run_cases};

const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");

#[test]
fn each_part_keeps_its_own_test() {
    run_cases(&[
        (
            "CR 608.2c: only the part whose colour was spent deals its damage",
            &[
                record!(witness_only "eb2524ae-899a-4f91-9feb-0716cf689db3"),
                BEARS,
                ORNITHOPTER,
            ],
            "any; 0H Firespout; 1B Grizzly Bears; 1B Ornithopter; 0B Mountain*3; libs Forest*8",
            "cast 0; hyb R; pay 3..=5; settle; recover",
            "zone 1=G1; zone 2=B",
        ),
        (
            "CR 608.2c: the denied test puts a counter once and draws the next time",
            &[
                record!(witness_only "c9db8f36-2c72-403e-b2b7-7cdfba5feaa4"),
                BEARS,
            ],
            "any; 0B Marcus, Mutant Mayor; 0B Grizzly Bears; libs Forest*8",
            "atk 1->1; blk -; to PostcombatMain; settle; chk ctr 1:+1=1; chk hand 0=0; to_turn 1; to_turn 0; atk 1->1; blk -; to PostcombatMain; settle; recover",
            "ctr 1:+1=1; hand 0=2",
        ),
        (
            "CR 702.1c, 702.11d: the same is true for each keyword, hexproof with its own quality",
            &[
                record!(witness_only "bad76170-c773-4be5-9457-20dc9f745cb4"),
                record!(witness_only "2e7c3881-6fa6-4fd2-ae86-9e3a0fcecdbd"),
                BEARS,
            ],
            "any; 0B Odric, Lunarch Marshal; 0B Sporeweb Weaver; 0B Grizzly Bears; libs Forest*8",
            "to BeginCombat; settle; recover",
            "kw 2=reach,hexproof from",
        ),
        (
            "CR 611.3a: one stated time governs both halves of a static",
            &[
                record!(witness_only "a0292e0b-7bb3-46d3-a29f-b54bce5b20f0"),
                BEARS,
            ],
            "any; 0B Hunter's Blowgun; 0B Grizzly Bears; 0B Forest*2; libs Forest*8",
            "act 0; t 1; pay 2,3; settle; chk kw 1=deathtouch; next_turn; recover",
            "kw 1=reach",
        ),
    ]);
}
