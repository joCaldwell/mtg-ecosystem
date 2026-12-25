//! CR 702.131, 702.195, 726: what a player has become, and who has it next.
use mtg_witness::{record, run_cases};

#[test]
fn players_gain_and_pass_on_marks() {
    const ADMIRAL: &str = record!(witness_only "b39f228f-d146-49c6-bab4-5304e0f742d8");
    run_cases(&[
        (
            "CR 726.4: a departing monarch's crown goes to the active player, who becomes the monarch",
            &[
                ADMIRAL,
                record!(witness_only "0d95ee14-9ff0-4d7f-be56-361a500ce36f"),
            ],
            "any; 0H Azure Fleet Admiral; 2B Custodi Lich; 3B Grizzly Bears; 0B Island*4; libs Forest*8",
            "play 0 pay=3..=6; settle; chk monarch=0; to_turn 2; concede 0; to_choice; t p3; settle; recover",
            "monarch=2; zone 2=G3; zone 1=B",
        ),
        (
            "CR 603.4: the opponent attacked is the monarch, so only that attacker grows",
            &[record!(witness_only "9e4656ba-c375-4ef8-ba1d-5a7b0833242f")],
            "any; 0B M'Baku, Jabari Chieftain; 2B Grizzly Bears*2; libs Forest*8",
            "to_choice; t p1; settle; chk monarch=1; to_turn 2; to BeginCombat; atk 1->1,2->3; settle; chk has_kw 1=Trample; to PostcombatMain",
            "life 1=37; life 3=38; monarch=2",
        ),
        (
            "CR 702.195b: a permanent that is two of the three counts once, and any turn can add the third",
            &[
                record!(witness_only "c91c7d6b-a502-4b66-9509-3c1eda00e763"),
                record!("de2440de-e948-4811-903c-0bbe376ff64d"),
                record!("1b9ec782-0ba1-41f1-bc39-d3302494ecb3"),
            ],
            "any; 0B Fíli the Pathfinder; 0B Mox Opal; 1B Grizzly Bears; 0H Bake into a Pie; 0B Swamp*4; libs Forest*8",
            "chk marks 0=-; chk pt 0=2/2; to_turn 1; pass 3; play 3 t=2 pay=4..=7; settle; recover",
            "marks 0=enduring_story; pt 0=3/3",
        ),
        (
            "CR 702.131a: a spell's ascend is its first step, checked once",
            &[record!(witness_only "c0dda0d0-1fae-4777-ba86-9fe7990bf3a8")],
            "any; 0H Secrets of the Golden City*2; 0H Island; 0B Island*9; libs Forest*8",
            "play 0 pay=3..=5; settle; chk marks 0=-; chk hand 0=4; land 2; play 1 pay=6..=8; settle",
            "marks 0=citys_blessing; hand 0=5",
        ),
    ]);
}
