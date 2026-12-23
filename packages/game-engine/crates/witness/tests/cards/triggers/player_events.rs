//! Abilities that watch what happens to a player: damage and life lost.
//! CR 119.2-3, 120.2-3, 603.2c.
use mtg_witness::{record, run_cases};

#[test]
fn damage_and_life_events_count_as_their_text_says() {
    run_cases(&[
        (
            "damage from two attackers is one loss of life, and a spell's is another",
            &[record!("8f933fae-6c0c-42d7-a817-14760d8285cd")],
            "0B Exquisite Blood; 0B Grizzly Bears*2; 0H Lightning Bolt; 0B Mountain; libs Island*8",
            "atk 1->1,2->1; blk -; to EndCombat; settle; chk life 0=44; chk life 1=36; \
             play 3 t=p1 pay=4; settle",
            "life 0=47; life 1=33",
        ),
        (
            "being dealt damage by two sources at once is one event of all of it",
            &[record!("1820af5c-9cc2-4b77-b4ca-86084442f087")],
            "0B Sun Droplet; 1B Grizzly Bears*2; libs Island*8",
            "to_turn 1; to Main; atk 1->0,2->0; blk -; to EndCombat; settle",
            "ctr 0:charge=4; life 0=36",
        ),
        (
            "each source an opponent controls that deals damage is its own event, a spell's too",
            &[record!("c82091b2-f2f1-4a85-80d6-91ab218f0a94")],
            "0B Farsight Mask; 1B Grizzly Bears*2; 1H Lightning Bolt; 1B Mountain; libs Island*8",
            "to_turn 1; to Main; play 3 t=p0 pay=4 prio; to_choice; opt y; settle; chk hand 0=1; recover; \
             atk 1->0,2->0; blk -; to_choice; opt y; to_choice; opt n; settle",
            "hand 0=2; life 0=33",
        ),
    ]);
}
