//! CR 118.3, 122.1, 601.2h: counters that chosen permanents pay with.
use mtg_witness::{record, run_cases};

const BALLISTA: &str = record!("4b515bb0-f275-4400-8032-3173b799ab40");
const ORNITHOPTER: &str = record!("a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba");
const SYLEX: &str = record!("38347ab3-ae43-4d10-b665-8520ace0eb76");

#[test]
fn shared_counters() {
    run_cases(&[
        (
            "three counters off two creatures, two kinds off one of them",
            &[
                record!("84be8354-0bfa-4df1-868a-13197bd49191"),
                BALLISTA,
                ORNITHOPTER,
            ],
            "any; 0B Tayam, Luminous Enigma; 0H Walking Ballista; 0H Ornithopter; 0B Forest*7; libs Forest*9",
            "cast 1; x 2; pay 3..=6; settle_stack; cast 2; settle_stack; act 0; pay 7..=9; div 1,1,2; restore; t ctr:+1; restore; recover; t ctr:vigilance; to_choice; pickc 10; settle_stack",
            "ctr 1:+1=1; ctr 1:vigilance=0; ctr 2:vigilance=0; zone 10=B",
        ),
        (
            "ten counters, its own among them, beside its sacrifice",
            &[SYLEX, record!("01546b7d-a233-4176-8843-d732074dc5b6")],
            "any; 0B The Filigree Sylex; 0B Doubling Season*4; libs Forest*9",
            "act 0; settle_stack; chk ctr 0:oil=16; to_turn 0; act 0.2; t p1; settle_stack",
            "zone 0=G0; life 1=30",
        ),
        (
            "X is at most the counters there are to share",
            &[record!("550b8bee-1773-427b-b300-aaceff243e11"), BALLISTA],
            "any; 0B Retribution of the Ancients; 0H Walking Ballista*2; 0B Swamp*7; 1B Llanowar Elves; libs Forest*9",
            "cast 1; x 1; pay 3,4; settle_stack; cast 2; x 2; pay 5..=8; settle_stack; act 0; chk x_max=3; x 2; t 10; pay 9; div 1,2; settle_stack",
            "zone 1=G0; ctr 2:+1=1; zone 10=G1",
        ),
        (
            "a counter removed as an effect resolves",
            &[record!("f91407fe-3c3b-4ffc-81de-cb8c5b0fe526"), SYLEX],
            "any; 0B Chisei, Heart of Oceans; 0B The Filigree Sylex; libs Forest*9",
            "act 1; settle_stack; to_turn 1; to_choice; flag accept; restore; pickc 1; settle_stack",
            "zone 0=B; ctr 1:oil=0",
        ),
        (
            "a counter put on a creature as a spell is cast",
            &[record!("464749e1-9df2-47d0-8fcd-516f566022b5")],
            "any; 0H Lethal Sting; 0B Swamp*3; 0B Grizzly Bears; 1B Grizzly Bears; libs Forest*9",
            "cast 0; t 5; pay 1..=3; pickc 4; restore; settle_stack",
            "zone 5=G1; ctr 4:-1=1",
        ),
    ]);
}
