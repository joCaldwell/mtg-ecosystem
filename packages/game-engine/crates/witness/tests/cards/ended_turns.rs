//! CR 725.1: effects that end the turn.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 9] = [
    record!("55bc6a7e-2356-48f0-a93a-8bf19044ee4b"), // Time Stop
    record!("79d46e09-2548-440f-9c02-3c3dc39a0cd1"), // Sundial of the Infinite
    record!("e611a3e0-eb0e-466e-a771-51310eeb34cd"), // Glorious End
    record!("c9a45c28-826e-4e6e-8adc-1368ea1af11a"), // Ultima
    record!("9d2d6479-531c-4ce1-b52b-00e36fa63b64"), // Rancor
    record!("b23a3d30-6b8e-4aad-890f-db0c3af43ace"), // Flickerwisp
    record!("72e56963-a9dd-44dc-a4d3-992b4d89dd28"), // Time Stretch
    record!("8d0adc5c-3fdd-4e22-b783-5651f8e57b65"), // Final Fortune
    record!("d1a60f44-7696-49ee-91fb-cab5b3102962"), // Wurmcoil Engine
];

/// Whose turn it is and its number.
fn turn(g: &Game) -> (u8, u64) {
    let rules = &g.state.rules;
    (rules.active.unwrap().0, rules.turn.number)
}

/// CR 725.1b: the spell below on the stack never resolves.
#[test]
fn ending_the_turn_exiles_the_whole_stack() {
    let mut g = setup(
        &CARDS,
        "0H Time Stretch; 0B Island*10; 1H Time Stop; 1B Island*6; libs Island*9",
    );
    let (_, number) = turn(&g);
    exec(&mut g, "play 0 t=p0 prio; pass; play 11 check; restore");
    check(&g, "zone 0=E; zone 11=E; stack=0");
    assert_eq!(turn(&g), (1, number + 1));
    exec(&mut g, "next_turn");
    assert_eq!(turn(&g), (2, number + 2));
}

/// CR 725.1d, 725.1e: no damage and no end step follow, but turns that wait
/// still come, and the text after "end the turn" waits for a later end step.
#[test]
fn a_turn_ended_in_combat_deals_no_damage_and_has_no_end_step() {
    let mut g = setup(
        &CARDS,
        "0H Final Fortune; 0B Mountain*2; 0B Wurmcoil Engine; 0B Sundial of the Infinite; \
         1H Glorious End; 1B Mountain*3; libs Mountain*9",
    );
    let (_, number) = turn(&g);
    exec(
        &mut g,
        "play 0 check; atk 3->1; blk -; pass; play 5 check; restore; chk life 1=40",
    );
    assert_eq!(turn(&g), (0, number + 1));
    // CR 725.1b: the ability that would make them lose is exiled too.
    exec(
        &mut g,
        "to End; chk stack=1; use 4 check; restore; chk live 0=y",
    );
    assert_eq!(turn(&g), (1, number + 2));
    exec(
        &mut g,
        "to End; chk stack=1; settle; chk live 1=n; chk live 0=y",
    );
}

/// CR 725.1a, 725.1f: what triggered before the turn ended is gone, and what
/// triggers as it ends is put on the stack in the cleanup step, after which
/// comes another one.
#[test]
fn what_triggers_as_the_turn_ends_waits_for_cleanup() {
    let ended = || {
        let mut g = setup(
            &CARDS,
            "0H Ultima; 0H Rancor; 0B Plains*5; 0B Forest; 0B Wurmcoil Engine; \
             1H Time Stop; 1B Island*6; libs Island*9",
        );
        exec(
            &mut g,
            "play 1 t=8 check; play 0 prio; pass 4; req; restore",
        );
        check(&g, "step=Cleanup; stack=1; tok 0=0; zone 0=E; zone 1=G0");
        g
    };
    let mut g = ended();
    let (_, number) = turn(&g);
    exec(&mut g, "settle; chk zone 1=H0; chk step=Cleanup; next_turn");
    assert_eq!(turn(&g), (1, number + 1));
    // CR 725.1d: ended again in the cleanup step.
    let mut g = ended();
    exec(&mut g, "pass; play 9 check; chk zone 1=G0; restore");
    assert_eq!(turn(&g), (1, number + 1));
}

/// CR 603.7b: the next end step may be turns away.
#[test]
fn a_card_exiled_until_the_next_end_step_waits_while_turns_are_ended() {
    let mut g = setup(
        &CARDS,
        "0H Flickerwisp; 0B Plains*3; 2B Wurmcoil Engine; 1H Time Stop*2; 1B Island*6; \
         libs Island*9",
    );
    exec(
        &mut g,
        "play 0 prio; choice; t 4; settle_stack; chk zone 4=E; pass; play 5 check",
    );
    exec(
        &mut g,
        "to_main 1; restore; play 6 check; restore; chk zone 4=E",
    );
    exec(&mut g, "to_main 2; restore; to End; settle; chk zone 4=B");
}
