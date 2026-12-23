//! Triggered abilities a resolution created that wait for each of their
//! events, or for one that may come after a condition is checked.
//! CR 514.2, 603.2c, 603.4, 603.7a-c.
use mtg_witness::{record, run_cases};

#[test]
fn created_abilities_trigger_each_time_until_they_end() {
    run_cases(&[
        (
            // Each cast triggers, one with the last still on the stack.
            "a saga chapter's ability triggers for each spell cast that turn",
            &[record!("6107f9aa-3373-4166-b4b8-a26fd6d69c72")],
            "0H Showdown of the Skalds; 0B Plains*2; 0B Mountain*2; 0H Giant Growth*3; 0B Grizzly Bears*2; 0B Forest*3; libs Island*12",
            "play 0 pay=1..=4; settle; to_turn 1; to_turn 0; to Main; settle; \
             cast 5; t 8; pay 10; to_choice; recover; t 8; recover; \
             cast 6; t 8; pay 11; to_choice; t 9; recover; settle; chk ctr 8:+1=1; chk ctr 9:+1=1; \
             to_turn 1; pass 3; play 7 t=8 pay=12; settle",
            "ctr 8:+1=1; ctr 9:+1=1",
        ),
        (
            "each creature that attacks this turn gets its counter, and none the next turn",
            &[record!("1601e553-31c2-4e04-9f0c-bc17e49eeff7")],
            "0B Basri, Devoted Paladin; 0B Grizzly Bears*2; libs Island*8",
            "use 0.1; settle; recover; atk 1->1,2->2; settle_order; chk ctr 1:+1=1; chk ctr 2:+1=1; \
             to_turn 1; to_turn 0; atk 1->1; settle",
            "ctr 1:+1=1; ctr 2:+1=1",
        ),
        (
            "one or more creatures damaging a player trigger once for that player",
            &[record!("d2341a16-ffde-42fa-9746-0d8888e812d4")],
            "0B Jace, Cunning Castaway; 0B Grizzly Bears*3; libs Island*8",
            "use 0.0; settle; atk 1->1,2->1,3->2; blk -; blk -; to EndCombat; settle_order",
            "life 1=36; life 2=38; gy 0=2; hand 0=0",
        ),
        (
            "an if checked again as the ability resolves",
            &[record!("53129de9-4809-4c8c-9d11-37369899e70a")],
            "0H Fight for the Throne; 0B! Isamaru, Hound of Konda; 0B Forest*2; 0B Swamp*3; 1B Grizzly Bears; 0H Murder; libs Island*8",
            "play 0 t=1,7 pay=2,3 prio; pass 4; req; recover; chk stack=1; chk zone 7=G1; \
             play 8 t=1 pay=4..=6 prio; choice; flag cmd; settle",
            "monarch=-",
        ),
        (
            "a tap that only the waiting ability sees destroys the creature until your next turn",
            &[record!("23cf095c-d43e-4a80-9bc5-f0f46ff885c4")],
            "0H Don't Move; 0B Plains*5; 1B Grizzly Bears; 0B Grizzly Bears; libs Island*8",
            "play 0 pay=1..=5; settle; to_turn 1; to Main; atk 6->0; settle; chk zone 6=G1; \
             to_turn 0; to Main; atk 7->1; blk -; to Main2",
            "zone 7=B; life 1=38",
        ),
    ]);
}

/// CR 202.3e, 511.2, 514.3a, 603.7a-b, 608.2h.
#[test]
fn created_abilities_wait_for_the_moment_their_text_names() {
    run_cases(&[
        (
            "the next main phase is this turn's second, and the countered spell's mana value is kept",
            &[record!("74d3277a-38e5-4732-afed-084a56148f20")],
            "0H Mana Drain; 0B Island*2; 0H Grizzly Bears; 0B Forest*2; libs Island*8",
            "cast 3; pay 4,5; cast 0; t s0; pay 1,2; settle; chk zone 3=G0; recover; to Main2; settle",
            "mana 0=C:2",
        ),
        (
            "the end of the combat in which it blocked",
            &[record!("22b0de2d-47a8-4269-ba21-4bc2b4b10b40")],
            "0B Wall of Junk; 1B Grizzly Bears; libs Island*8",
            "to_turn 1; to Main; atk 1->0; blk 0->1; settle; chk zone 0=B; recover; to EndCombat; settle",
            "zone 0=H0; life 0=40",
        ),
        (
            "a trigger in the cleanup step is put on the stack there",
            &[record!("f0db78c7-09b5-4981-8ca8-6dbab597c5d9")],
            "0H Waylay; 0B Plains*3; libs Island*8",
            "play 0 pay=1..=3; settle; to End; chk tok 0=3; to Cleanup; chk stack=1; recover; settle; \
             chk tok 0=0; to_turn 1",
            "tok 0=0",
        ),
        (
            "an optional exile that was declined creates nothing",
            &[
                record!("98a89d5c-871c-4da6-a502-9fdb7bdfccff"),
                record!("5e719329-612e-4ad5-ac95-6eb5328738ab"),
            ],
            "0B Hikari, Twilight Guardian; 0H Permeating Mass*2; 0B Forest*2; libs Island*8",
            "cast 1; pay 3; to_choice; opt n; settle; to End; chk stack=0; chk triggers=0; \
             to_turn 1; to_turn 0; to Main; cast 2; pay 4; to_choice; opt y; settle; chk zone 0=E; recover; to End; settle",
            "zone 0=B",
        ),
    ]);
}
