//! Abilities that watch a card or permanent reach a hand, a graveyard from
//! anywhere, or exile. CR 113.6k, 400.7, 603.2c, 603.6c, 701.9a.
use mtg_witness::{record, run_cases};

#[test]
fn cards_and_permanents_trigger_where_they_go() {
    run_cases(&[
        (
            "a returned token was still a permanent of its owner's",
            &[
                record!("22c49415-e8d2-4b4c-b021-57ee54670f86"),
                record!("5b2364d7-a811-4595-a1b4-224c70555ffa"),
                record!("837182db-1bf3-4a2c-bd01-1af9d9873561"),
            ],
            "any; 0B Warped Devotion; 1H Raise the Alarm; 0H Unsummon; 0H Island; 1B Plains*2; \
             0B Island; 1H Forest; libs Island*8",
            "to_turn 1; to Main; play 1; to_turn 0; to Main; play 2 t=T0 prio; to_choice; pickc 7; settle",
            "tok 1=1; hand 1=1; hand 0=2",
        ),
        (
            "a creature shuffles itself away wherever it was put into the graveyard from",
            &[
                record!("c363725f-15cf-4955-aaf1-536b1f8daaed"),
                record!("992d9a72-d34d-47d7-96fb-37f0efb515ef"),
            ],
            "1H Serra Avatar; 0H Hymn to Tourach; 0B Swamp*2; libs Island*8",
            "play 1 t=p1; settle",
            "gy 1=0; hand 1=0; zone 0=L1; lib 1=9",
        ),
        (
            "only an opponent's discard makes the four tokens",
            &[
                record!("57fe5c94-ee93-45c6-bf7e-89d177d0fe70"),
                record!("992d9a72-d34d-47d7-96fb-37f0efb515ef"),
            ],
            "1H Metrognome; 0H Hymn to Tourach*2; 0H Metrognome; 0B Swamp*4; libs Island*8",
            "play 1 t=p1; settle; play 2 t=p0; settle",
            "tok 1:Gnome Token=4; gy 1=1; tok 0=0; gy 0=3",
        ),
        (
            "cards exiled from your graveyard together are counted once",
            &[
                record!("9bdef081-1408-4125-82c3-04296dee05d5"),
                record!("a6436330-f35a-4d31-9230-03e0c62f9e7e"),
            ],
            "0B Rakshasa Vizier; 0H Calamity's Wake; 0B Plains*2; 0G Grizzly Bears*3; \
             1G Grizzly Bears; libs Island*8",
            "play 1; settle",
            "pt 0=7/7",
        ),
        (
            "a card exiled from your library is one or more",
            &[record!("a0be9bb2-3234-4c6c-b8ce-0879b1f43003")],
            "0B Laelia, the Blade Reforged; libs Island*8",
            "atk 0->1; settle",
            "exile=1; pt 0=3/3",
        ),
        (
            // CR 109.3, 406.3a: neither the owner nor being a card is a characteristic.
            "a card exiled face down counts for the one who watches the library, not the graveyard",
            &[
                record!("a0be9bb2-3234-4c6c-b8ce-0879b1f43003"),
                record!("9bdef081-1408-4125-82c3-04296dee05d5"),
                record!(witness_only "94a844d2-0574-45a7-b347-e0e329767c42"),
            ],
            "any; 0B Laelia, the Blade Reforged; 0B Rakshasa Vizier; 1B Rakshasa Vizier; \
             0B Necropotence; libs Island*8",
            "act 3; settle_stack; chk pt 0=3/3; restore; recover",
            "exile=1; pt 0=3/3; pt 1=4/4; pt 2=4/4",
        ),
        (
            "a milled creature may come onto the battlefield",
            &[
                record!("dc65bb62-4ba2-4ec1-b3b9-9c51e64cbfc8"),
                record!("83101ba8-a569-4827-8c53-9ca0dfcd59a7"),
            ],
            "0H Thought Scour; 0B Island; 0L Narcomoeba*2; libs Island*8",
            "play 0 t=p0 prio; to_choice; opt y; to_choice; opt n; settle",
            "gy 0=2",
        ),
    ]);
}
