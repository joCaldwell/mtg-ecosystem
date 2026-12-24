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
        (
            "a card's ability in a graveyard is a source, but no creature, that deals damage",
            &[
                record!("c82091b2-f2f1-4a85-80d6-91ab218f0a94"),
                record!("b9538d53-480b-481a-abbf-83ab17e1a45b"),
                record!("900b9409-9c16-414d-8674-2ea42c2415a1"),
            ],
            "0B Farsight Mask; 0B No Mercy; 1B Grizzly Bears; 1H Magmakin Artillerist; 1B Mountain*2; libs Island*8",
            "to_turn 1; to Main; act 3; pay 4,5; to_choice; recover; opt y; settle; chk hand 0=1; chk hand 1=2; \
             atk 2->0; blk -; to_choice; opt n; settle",
            "hand 0=1; life 0=37; zone 2=G1",
        ),
    ]);
}

/// CR 115.1, 603.10c, 700.13-14, 701.3d, 701.23a, 701.24a.
#[test]
fn actions_of_a_player_and_attachments_trigger() {
    run_cases(&[
        (
            "a spell at yourself is no crime, one at an opponent is",
            &[record!("bb02e64c-0c4a-41ae-972e-ce83e6fc4cb9")],
            "0B Blood Hustler; 0B Mountain*2; 0H Lightning Bolt*2; libs Island*8",
            "play 3 t=p0 pay=1; chk ctr 0:+1=0; play 4 t=p1 pay=2 prio; recover; settle",
            "ctr 0:+1=1; life 0=37; life 1=37",
        ),
        (
            "the spell that brings the turn's spending to four expends it, once",
            &[record!("0a2fbdd3-4940-4bbf-ae19-f6d00d7ff294")],
            "0B Junkblade Bruiser; 0B Forest*6; 0H Grizzly Bears*3; libs Island*8",
            "play 7 pay=1,2; chk pt 0=4/5; play 8 pay=3,4 prio; recover; settle; chk pt 0=6/6; \
             play 9 pay=5,6",
            "pt 0=6/6",
        ),
        (
            "an opponent's one search and one shuffle are two events",
            &[
                record!("372633d9-ac74-4630-a1ae-a1906bb2aed0"),
                record!("08b13e1f-27ca-40a8-b5ed-88ac933d24bf"),
                record!("0c85b8f7-0bd0-4680-9ec5-d4b110460a54"),
            ],
            "0B Cosi's Trickster; 0B Archivist of Oghma; 1B Fabled Passage; libs Forest*8",
            "to_turn 1; to Main; act 2; to_choice; recover; pickc -; to_choice; opt y; settle",
            "ctr 0:+1=1; life 0=41; hand 0=1",
        ),
        (
            "Equipment that moves or leaves lets go of its creature",
            &[
                record!("c48cf069-eb20-4a61-b58c-b031ec22a5f0"),
                record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728"),
            ],
            "0B Grafted Wargear; 0B Grizzly Bears*2; 0B Forest*2; 0H Naturalize; libs Island*8",
            "use 0 t=1; use 0 t=2 prio; recover; settle; chk zone 1=G0; chk zone 2=B; \
             play 5 t=0 pay=3,4; settle",
            "zone 0=G0; zone 2=G0",
        ),
        (
            "a player who becomes the target counters what targets them",
            &[record!("98709d61-4da4-4d3a-a654-bb2a7a0edb6b")],
            "0B Amulet of Safekeeping; 1H Lightning Bolt; 1B Mountain; libs Island*8",
            "to_turn 1; to Main; play 1 t=p0 pay=2 prio; recover; to_choice; opt n; settle",
            "life 0=40; zone 1=G1",
        ),
    ]);
}
