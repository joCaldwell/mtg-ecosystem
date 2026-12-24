//! CR 702.170, 702.185: a card exiled by plot or warp is cast on a later turn.
use super::*;

const TIGER: &str = record!("94c9aea7-564d-4fc8-ae14-7b22cba18b95");
const PLASMA: &str = record!("ac5258c1-5b46-4892-a445-bfd56875f039");
const DJINN: &str = record!("7dbb540f-ee96-4115-b6ef-28ffc73da8b7");
const PROTEUS: &str = record!("c3acf94e-3adc-4397-a736-3f6072a5967d");
const KELLAN: &str = record!("9b3ddd31-c058-4846-8784-25c7a9bbcb31");

#[test]
fn a_card_exiled_to_be_cast_waits_for_a_later_turn() {
    run_cases(&[
        (
            "warp: exiled at the end step, then cast at its printed cost to stay; a spell was warped this turn",
            &[TIGER, PLASMA],
            "any; 0H Red Tiger Mechan; 0H Plasma Bolt; 0B Mountain*4; libs Mountain*3",
            "cast 0; add_cost warp; req; chk cost=1+R; pay 2,3; settle_stack; cast 1; t p1; pay 4; settle_stack; chk life 1=37; to_turn 1; chk zone 0=E; recover; to_turn 0; to_main 0; cast 0; req; chk cost=3+R; pay 2..=5; settle_stack; to_turn 1",
            "zone 0=B",
        ),
        (
            "plot: cast for nothing, only in a main phase of a later turn",
            &[DJINN],
            "any; 0H Djinn of Fool's Fall; 0B Island*4; libs Island*3",
            "req; exile_hand 0; pay 1..=4; chk zone 0=E; req; chk can_cast 0=n; recover; to_turn 0; chk can_cast 0=n; to_main 0; cast 0; settle",
            "zone 0=B; tap 1=n",
        ),
        (
            "an effect plots a card from the hand",
            &[KELLAN, PLASMA],
            "any; 0H Kellan Joins Up; 0H Plasma Bolt; 0B Forest; 0B Plains; 0B Island; libs Island*3",
            "cast 0; pay 2..=4; choice; pickc 1; settle; chk zone 1=E; chk can_cast 1=n; recover; to_turn 0; to_main 0; cast 1; t p1; settle",
            "zone 1=G0; life 1=38; tap 2=n",
        ),
        (
            "CR 118.9a: a plotted card with morph is cast for nothing, so not face down for {3}",
            &[KELLAN, PROTEUS],
            "any; 0H Kellan Joins Up; 0H Proteus Machine; 0B Forest; 0B Plains; 0B Island; libs Island*3",
            "cast 0; pay 2..=4; choice; pickc 1; settle; to_turn 0; to_main 0; req",
            "can_cast 1=y; can_cast_down 1=n",
        ),
    ]);
}
