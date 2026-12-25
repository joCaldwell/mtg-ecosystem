//! CR 101.4, 118.12, 608.2d: one question for each "may" and each "unless", and what everyone then does at once.
use super::*;
use mtg_witness::run_cases;

const MAULER: &str = record!("fa0a4765-5799-4464-88b6-6d1b15889eb5");
const ARTIST: &str = record!("310f141c-7f37-4729-aed6-dd9c09db448d");
const BEARS: &str = record!("14c8f55d-d177-4c25-a931-ebeb9e6062a0");
const PIKER: &str = record!("50608184-90d3-43d2-a221-deb186c78323");
const ORB: &str = record!("bb039957-9e88-48cf-b41c-38d42eb87251");
const GAMBIT: &str = record!("25fcf381-6f0a-49ef-9c41-f202be7d8368");
const COMMAND: &str = record!("25434ea3-bcfa-4dae-a16e-10ab87ce32af");
const STAG: &str = record!("b1b67851-23d3-4799-ab29-15bce7bb2c39");

#[test]
fn everyone_decides_before_anyone_acts() {
    run_cases(&[
        (
            "each player's sacrifice waits for the last choice, and creatures that die together see each other",
            &[MAULER, ARTIST, BEARS],
            "any; players=2; 0B Bellowing Mauler; 0B Blood Artist; 1B Grizzly Bears",
            "to_choice; pick 2; chk zone 1=B; pick 1; choice; t p1; choice; t p1; settle_stack",
            "zone 1=G0; zone 2=G1; life 0=42; life 1=38",
        ),
        (
            "one who leaves pays nothing, nor does one whose creature left with its owner",
            &[MAULER, BEARS, PIKER],
            "any; players=4; 0B Bellowing Mauler; 3>1B Grizzly Bears; 2B Goblin Piker",
            "to_choice; pick 0; pick 1; leaves; concede 3; recover; pick 1; settle_stack",
            "zone 2=G2; life 0=36; life 1=36; life 2=40",
        ),
        (
            "a card to discard stays hidden until everyone has chosen",
            &[ORB, BEARS, PIKER],
            "any; players=3; 0B Polygraph Orb; 0B Swamp*2; 0G Grizzly Bears*2; 1H Goblin Piker; 2H Goblin Piker",
            "act 0; pay 1,2; pickc 3,4; pass 3; to_choice; chk offer_count=2; pick 1; chk hand 1=1; chk sees 2:5=n; pick 1; settle_stack",
            "zone 5=G1; zone 6=G2; life 1=40; life 2=40",
        ),
    ]);
}

#[test]
fn a_question_is_asked_only_when_its_answer_could_matter() {
    run_cases(&[
        (
            "a player whose hand is hidden is asked even when it holds nothing to put",
            &[GAMBIT, BEARS, ARTIST],
            "any; 0H Divine Gambit; 0B Plains*2; 1B Grizzly Bears; 1H Blood Artist",
            "cast 0; t 3; pay 1..=2; to_choice; chk choosing 1=1,1,0; pick -; settle_stack",
            "zone 3=E; zone 4=H1",
        ),
        (
            "a player with an empty hand is not asked to discard",
            &[COMMAND, BEARS],
            "any; 0H Mishra's Command; 0B Mountain*3; 1B Grizzly Bears",
            "cast 0; mode 0,1; x 1; t p1,4; pay 1..=3; settle_stack",
            "dmg 4=1; zone 0=G0",
        ),
        (
            "an accepted fight deals both creatures' damage",
            &[STAG, BEARS],
            "any; 0H Somberwald Stag; 0B Forest*5; 1B Grizzly Bears",
            "cast 0; pay 1..=5; to_choice; t 6; to_choice; opt y; settle_stack",
            "zone 6=G1; dmg 0=2",
        ),
    ]);
}
