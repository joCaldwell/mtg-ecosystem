//! CR 120.3-4, 614.16, 702.80, 702.90, 704.5c: wither, infect, poison loss, and per-controller shares.
use super::*;
use mtg_witness::{check, exec, setup};

const BLAST: &str = record!("e296581d-01ac-43bf-898c-2edb4c81bcbe");
const RAM_GANG: &str = record!("30d2437a-87c9-4f88-8fb8-b686d6522677");
const ELF: &str = record!("9d95d173-5c7f-4e0c-bcdc-9b90fcd7339b");
const FLENSERMITE: &str = record!("4b63bf36-cd0e-41d8-b0ca-aac459d91f3f");
const STRIKE: &str = record!("95a53dd7-76dc-46f1-8833-fafd02ba49c4");
const VIZIER: &str = record!("79770e65-740a-44c7-bea2-a24e6a722c22");
const SEASON: &str = record!("01546b7d-a233-4176-8843-d732074dc5b6");
const PARIAH: &str = record!("2c5c8250-1860-42a1-a335-071f54830d37");
const PYROMANCER: &str = record!("29b3cb3e-aeb1-43eb-8095-9f7881aa34bd");
const TURN_TO_FROG: &str = record!("74c4c1e2-c50d-4c8f-889a-0d5674dc6d67");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const NEST: &str = record!("1f21cf59-6390-44b4-ab2e-ef290dfd8c85");
const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const WORD: &str = record!("b80d2841-03b0-42d3-ac9b-51e793b1dc24");

#[test]
fn wither_infect_poison_loss_planeswalker_and_nest_of_scarabs() {
    // Wither spell & combat creature apply Vizier + Doubling Season counter replacements.
    for (src, combat) in [("0H Puncture Blast", false), ("0B Boggart Ram-Gang", true)] {
        let mut g = setup(
            &[BLAST, RAM_GANG, VIZIER, SEASON],
            &format!(
                "any; profile=damage-placements; unstarted; {src}; 0B Mountain*3; 1B Colossal Dreadmaw; 1B Doubling Season; 1B Vizier of Remedies; libs Forest*3"
            ),
        );
        if combat {
            exec(&mut g, "atk 0->1; blk 4->0; to Main2");
        } else {
            exec(&mut g, "play 0 t=4 pay=1..=3");
        }
        check(&g, "ctr 4:-1=4; dmg 4=0");
    }

    // 10th poison counter from infect causes SBA loss.
    let mut g = setup(
        &[ELF],
        "any; profile=damage-placements; unstarted; 0B Glistener Elf*10; libs Forest*3",
    );
    exec(
        &mut g,
        "atk 0->1,1->1,2->1,3->1,4->1,5->1,6->1,7->1,8->1,9->1; blk -; to Main2; chk live 1=n; chk life 1=40; chk poison 1=10",
    );

    // Wither removes loyalty from planeswalker and adds -1/-1 counters only if also a creature.
    for creature in [false, true] {
        let mut g = setup(
            &[BLAST, JACE, COATING, ENSOUL],
            "any; profile=damage-placements; unstarted; 0H Puncture Blast; 1B Jace Beleren; 0B Liquimetal Coating; 0H Ensoul Artifact; 0B Island*2; 0B Mountain*3; libs Forest*6",
        );
        exec(&mut g, "to_main 1; act 1.0; settle; to_main 0");
        if creature {
            exec(&mut g, "use 2 t=1 check; play 3 t=1 pay=4,5 check");
        }
        exec(&mut g, "play 0 t=1 pay=6..=8");
        check(
            &g,
            &format!(
                "ctr 1:loyalty=2; dmg 1=0; ctr 1:-1={}",
                if creature { 3 } else { 0 }
            ),
        );
    }

    // Granted infect reads control change (Word of Seizing -> poison), departure (Unsummon -> poison), ability loss (Turn to Frog -> damage).
    for (resp, pay, want) in [
        ("Word of Seizing", "4..=8", "life 3=40; poison 3=1"),
        ("Unsummon", "9", "life 3=40; poison 3=1"),
        ("Turn to Frog", "4,9", "life 3=39; poison 3=0"),
    ] {
        let mut g = setup(
            &[STRIKE, PYROMANCER, WORD, TURN_TO_FROG],
            &format!(
                "any; profile=damage-placements; unstarted; 0B Prodigal Pyromancer; 0H Tainted Strike; 0B Swamp; 1H {resp}; 1B Mountain*5; 1B Island; libs Forest*2"
            ),
        );
        exec(
            &mut g,
            &format!("play 1 t=0 pay=2; act 0; t p3; pass; play 3 t=0 pay={pay} prio; settle"),
        );
        check(&g, want);
    }

    // Nest of Scarabs binds only its controller's counter share (P0 gets 1, P1 gets 3).
    let mut g = setup(
        &[FLENSERMITE, RAM_GANG, PARIAH, OX, NEST],
        "any; profile=damage-placements; unstarted; 0B Flensermite; 0B Grizzly Bears; 0B Yoked Ox; 1B Boggart Ram-Gang; 1H Pariah; 1B Plains*3; 0B Nest of Scarabs; 1B Nest of Scarabs; libs Forest*3",
    );
    exec(
        &mut g,
        "to_main 1; play 4 t=2 pay=5..=7 check; to_main 0; atk 0->1,1->1,2->1; blk 3->2; to Main2",
    );
    check(&g, "zone 2=G0; tok 0=1; tok 1=3");
}
