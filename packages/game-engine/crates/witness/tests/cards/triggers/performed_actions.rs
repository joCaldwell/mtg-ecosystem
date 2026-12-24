//! "When you do", "when you [do it] this way" and the modes such a trigger
//! offers. CR 603.12, 603.12a, 700.2b.
use mtg_witness::{record, run_cases};

#[test]
fn an_action_of_the_resolving_ability_triggers() {
    run_cases(&[
        (
            "the card discarded this way, two instructions after the draw",
            &[record!("3a721a4c-696b-44d1-858d-20040bd01909")],
            "any; 0B Talion's Messenger; 0H Island; libs Island*8",
            "atk 0->1; to_choice; pickc 1; restore; to_choice; restore; t 0; restore; settle",
            "ctr 0:+1=1; gy 0=1; hand 0=1",
        ),
        (
            "energy pays for it, and the land is the attacked player's",
            &[
                record!("5ae50388-7e36-4a83-a618-0148944c5099"),
                record!("04b7362d-0490-4cb0-b5d7-2a7732f659ce"),
            ],
            "any; 0H The Motherlode, Excavator; 0B Mountain*9; 1B Bojuka Bog*2; 2B Bojuka Bog*4; \
             1B Grizzly Bears; libs Island*8",
            "play 0 prio; to_choice; pickp 2; settle; to_turn 1; to_turn 0; to Main; atk 0->1; to_choice; \
             opt y; to_choice; restore; chk offer_objs=10,11; t 10; restore; settle",
            "zone 10=G1; zone 11=B; energy 0=0",
        ),
        (
            "the X its payment chose is the X of its text",
            &[record!("55cec4bc-3de6-4c0d-a4cc-c5a30849fbda")],
            "any; 0B Wildborn Preserver; 0H Grizzly Bears*2; 0B Forest*7; libs Island*8",
            "play 1 prio; to_choice; opt y; num 2; pay 5,6; restore; settle; chk ctr 0:+1=2; \
             play 2 prio; to_choice; opt y; num 0; pay; chk stack=1; restore; settle",
            "ctr 0:+1=2",
        ),
        (
            "two of three modes, chosen as it is put on the stack",
            &[record!("8e62d05a-6efd-4764-bca8-97895e0cb613")],
            "any; 0B Caesar, Legion's Emperor; 0B Grizzly Bears; libs Island*8",
            "atk 0->1; to_choice; pickc 1; to_choice; restore; mode 0,2; restore; \
             pickp 1; restore; to_choice; pickp 1; to_choice; pickp 2; settle",
            "tok 0=2; life 1=38; hand 0=0",
        ),
    ]);
}
