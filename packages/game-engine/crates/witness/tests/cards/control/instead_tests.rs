//! CR 608.2c–d, 614.15: printed "instead" alternatives (Careful Consideration, Dark Temper, Ether Well).
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CAREFUL_CONSIDERATION: &str = record!("2b34b361-7b0e-4464-874c-ceb501bc5ecc");
const DARK_TEMPER: &str = record!("3a0ea41e-b4f5-4aa1-9f7a-158485313c64");
const ETHER_WELL: &str = record!("a2b6faca-3321-45d2-a027-ff3a8ae61f10");

#[test]
fn printed_instead_alternatives_pick_exact_branch() {
    // Careful Consideration: main phase replaces whole sentence (draw 4 discard 2); end step does draw 4 discard 3.
    for (step, discards) in [("PrecombatMain", 2u32), ("End", 3)] {
        let mut g = setup(
            &[CAREFUL_CONSIDERATION],
            &format!("step={step}; 0H Careful Consideration; 0B Island*4; libs Island*6"),
        );
        exec(
            &mut g,
            "play 0 t=p1 pay=1..=4 prio; to_choice; chk reason=1:ResolveDiscard; chk hand 1=4; restore; recover",
        );
        let picks = if discards == 2 { "0,1" } else { "0,1,2" };
        exec(
            &mut g,
            &format!(
                "pick {picks}; settle; restore; recover; chk hand 1={}; chk gy 1={discards}",
                4 - discards
            ),
        );
    }

    // Dark Temper: without black permanent deals 2 damage; with Typhoid Rats destroys Nighthawk instead.
    for black in [false, true] {
        let extra = if black { "; 0B Typhoid Rats" } else { "" };
        let mut g = setup(
            &[DARK_TEMPER],
            &format!("0H Dark Temper; 0B Mountain*3; 1B Vampire Nighthawk{extra}; libs Island*6"),
        );
        exec(
            &mut g,
            "play 0 t=4 pay=1..=3 prio; restore; recover; settle; restore; recover",
        );
        if black {
            check(&g, "zone 4=G1");
        } else {
            check(&g, "zone 4=B; dmg 4=2");
        }
    }

    // Ether Well: red target (Kamahl) offers optional bottom (6) vs top (0); green Bears goes straight to top (0).
    for (creature, accept, pos) in [
        ("Kamahl, Pit Fighter", Some(true), 6),
        ("Kamahl, Pit Fighter", Some(false), 0),
        ("Grizzly Bears", None, 0),
    ] {
        let mut g = setup(
            &[ETHER_WELL],
            &format!("0H Ether Well; 0B Island*4; 1B {creature}; libs Island*6"),
        );
        exec(&mut g, "play 0 t=5 pay=1..=4 prio; restore; recover");
        if let Some(yes) = accept {
            exec(
                &mut g,
                "to_choice; chk reason=0:OptionalEffect; restore; recover",
            );
            let labels = g.observe_seat(0).decision_context.unwrap().candidates;
            assert_eq!(labels[1].text, "Put on top of the library");
            exec(&mut g, if yes { "flag y" } else { "flag n" });
        }
        exec(&mut g, "settle; restore; recover; chk lib 1=7");
        assert_eq!(
            g.state.rules.libraries[&PlayerId(1)]
                .iter()
                .position(|c| *c == CardId(5)),
            Some(pos)
        );
    }
}
