//! Abilities that watch who attacks whom and what blocks what.
//! CR 506.5-6, 508.3a, 509.3e, 603.2c.
use mtg_witness::{record, run_cases};

#[test]
fn attacks_and_blocks_count_as_their_text_says() {
    run_cases(&[
        (
            "a creature attacks alone when no other one attacks anyone",
            &[record!("17df95b2-49ef-43ca-b3c8-66a270f457a7")],
            "0B Rogue Kavu; 0B Grizzly Bears; libs Island*8",
            "atk 0->1,1->2; settle; chk pt 0=1/1; to_turn 1; to_turn 0; to Main; atk 0->1; settle",
            "pt 0=3/1",
        ),
        (
            "each of two attackers can attack its player alone",
            &[record!("fa8b3557-b35a-4a68-ab85-cf09683f3bc5")],
            "0B Jiang Yanggu, Alone; 0B Grizzly Bears*3; libs Island*8",
            "atk 1->1,2->2,3->2; settle",
            "hand 0=1",
        ),
        (
            "creatures attacking you are one event, those attacking another player none",
            &[record!("2531eb1a-ae24-450a-b8e8-dbbd65eaad64")],
            "0B Reveille Squad; 0B Grizzly Bears; 1B Grizzly Bears*3; libs Island*8",
            "atk 1->1; blk -; to_turn 1; to Main; chk tap 1=y; \
             atk 2->0,3->0,4->2; to_choice; opt y; settle",
            "tap 1=n",
        ),
        (
            "two black blockers are one or more once",
            &[
                record!("3c6a32e8-0c2a-45cb-8b79-c7f022fe5129"),
                record!("58e4f299-bb32-4727-8498-a364166adc38"),
            ],
            "0B Serra Inquisitors; 1B Vodalian Zombie*2; libs Island*8",
            "atk 0->1; blk 1->0,2->0; settle",
            "pt 0=5/3",
        ),
    ]);
}
