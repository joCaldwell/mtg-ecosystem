//! Choices made in secret: what the others learn of one, and when.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{exec, record, run_cases, setup};

const STALKING_LEONIN: &str = record!("6ec98a34-5c04-423c-98e5-8cf3047135c1");
const PRISONERS_DILEMMA: &str = record!(witness_only "fecbbc79-2f74-46b3-a049-45736f904f58");
const ACT_OF_TREASON: &str = record!("9d08af23-9f4a-4097-9abc-3b17475ab744");

const LEONIN_BOARD: &str = "any; 0H Stalking Leonin; 0B Plains*3; 1B Grizzly Bears; 1H Act of Treason; 1B Mountain*3; libs Island*16";
const DILEMMA_BOARD: &str = "any; 0H Prisoner's Dilemma; 0B Mountain*5; libs Island*8";

/// Two games that differ only in the secret show every other seat the same
/// table, questions and events, step by step.
#[test]
fn a_secret_choice_tells_the_others_nothing() {
    for (cards, board, chooser, secrets, script) in [
        (
            &[STALKING_LEONIN, ACT_OF_TREASON][..],
            LEONIN_BOARD,
            0,
            ["pickp 1", "pickp 3"],
            "cast 0; pay 1..=3; choice; SECRET; settle; recover; to_turn 1; to_main 1; cast 5; t 0; pay 6..=8; settle; chk ctrl 0=1; chk can_act 0=n; to_turn 2; chk ctrl 0=0; concede 0; choice",
        ),
        (
            &[PRISONERS_DILEMMA],
            DILEMMA_BOARD,
            1,
            ["inst 0", "inst 1"],
            "cast 0; pay 1..=5; choice; SECRET; choice; recover; inst 1; choice; recover",
        ),
    ] {
        let seen = |secret: &str| {
            let mut tables = vec![];
            let mut game = setup(cards, board);
            let mut events = game.capture_table_events(|g| {
                for command in script.split("; ") {
                    exec(g, &command.replace("SECRET", secret));
                    for seat in (0..4).filter(|&seat| seat != chooser) {
                        // Between two questions there may be no table to show.
                        let seen = g.observe(PlayerId(seat), Budget::unlimited());
                        if let QueryResult::Complete(QueryValue::Observation(seen)) = seen {
                            tables.push((command, seat, serde_json::json!(seen)));
                        }
                    }
                }
            });
            events[usize::from(chooser)].clear();
            (tables, events)
        };
        let [(first, told), (second, also)] = secrets.map(seen);
        for (one, other) in first.iter().zip(&second) {
            assert_eq!(one, other);
        }
        assert_eq!(told, also);
    }
}

#[test]
fn a_secret_choice_is_revealed() {
    run_cases(&[
        (
            "the attacker of the player chosen is exiled, and that only once",
            &[STALKING_LEONIN, ACT_OF_TREASON],
            LEONIN_BOARD,
            "cast 0; pay 1..=3; choice; pickp 1; settle; to_turn 1; to Attackers; atk 4->0; pass 3; act 0; t 4; settle; chk can_act 0=n",
            "zone 4=E; kept 0=1",
        ),
        (
            "the attacker of a player not chosen stays",
            &[STALKING_LEONIN, ACT_OF_TREASON],
            LEONIN_BOARD,
            "cast 0; pay 1..=3; choice; pickp 2; settle; to_turn 1; to Attackers; atk 4->0; pass 3; act 0; t 4; settle",
            "zone 4=B; kept 0=2",
        ),
        (
            "all chose silence",
            &[PRISONERS_DILEMMA],
            DILEMMA_BOARD,
            "cast 0; pay 1..=5; choice; chk prompt 1=Secretly choose silence or snitch; chk vote 1=-; inst 0; choice; inst 0; choice; inst 0; settle",
            "life 1=36; life 2=36; life 3=36",
        ),
        (
            "all chose snitch",
            &[PRISONERS_DILEMMA],
            DILEMMA_BOARD,
            "cast 0; pay 1..=5; choice; inst 1; choice; inst 1; choice; inst 1; settle",
            "life 1=32; life 2=32; life 3=32",
        ),
        (
            "those who chose silence pay for the others",
            &[PRISONERS_DILEMMA],
            DILEMMA_BOARD,
            "cast 0; pay 1..=5; choice; inst 0; choice; inst 1; choice; inst 0; settle",
            "life 1=28; life 2=40; life 3=28",
        ),
    ]);
}
