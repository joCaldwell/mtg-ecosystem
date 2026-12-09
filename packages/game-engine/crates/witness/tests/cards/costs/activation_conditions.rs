//! Activation conditions at priority, payment and on the stack (CR 102.1, 602.5, 605.3a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_witness::{check, exec, setup};

const TEMPLE: &str = record!("cfdd5dc6-593e-495a-8cfe-3a56b3c4c7df");
const MOX_OPAL: &str = record!("de2440de-e948-4811-903c-0bbe376ff64d");
const TOME: &str = record!("65589538-d3c1-4dfd-a328-71f57f556212");
const GHOST_TOWN: &str = record!("f2c861d3-b302-4e84-b647-099551007269");

#[test]
fn temple_requires_five_lands_and_tome_locks_an_empty_hand() {
    for (forests, mana, pay) in [
        (3, "can_mana 0=n", "pay 2,3"),
        (4, "can_mana 0=y", "pay 0; req"),
    ] {
        let mut g = setup(
            &[TEMPLE, TOME],
            &format!(
                "0B Temple of the False God; 0B Fool's Tome; 0B Forest*{forests}; libs Forest*3"
            ),
        );
        check(&g, mana);
        check(&g, "can_act 1=y");
        exec(&mut g, "act 1");
        let temple = Candidate::Action {
            action: Action::ActivateMana { object: g.obj(0) },
        };
        assert_eq!(g.req().index(&temple).is_some(), forests == 4);
        exec(&mut g, pay);
        if forests == 4 {
            check(&g, "tap 0=y");
        }

        let StackKind::Activated {
            condition: Some(evidence),
            ..
        } = &g.state.rules.stack.last().unwrap().kind
        else {
            panic!("missing the Tome's activation evidence");
        };
        assert!(matches!(evidence.observed.as_slice(), [Observed::Value(n)] if *n == 0.into()));
        exec(&mut g, "restore; settle");
        check(&g, "hand 0=1; can_act 1=n");
        assert!(
            g.validate_activation(
                PlayerId(0),
                g.obj(1),
                ActivatedAbilityIdentity::Printed { index: 0 }
            )
            .is_err()
        );
    }
}

#[test]
fn metalcraft_counts_mox_opal_and_ghost_town_reads_the_active_player() {
    for (others, expected) in [(1, "can_mana 0=n"), (2, "can_mana 0=y")] {
        run(
            &[MOX_OPAL],
            &format!("0B Mox Opal; 0B Darksteel Relic*{others}; empty"),
            "",
            expected,
        );
    }

    let g = setup(
        &[GHOST_TOWN],
        "unstarted; 0B Ghost Town; 1B Ghost Town; empty",
    );
    for (card, seat, expected) in [(0, 0, false), (1, 1, true)] {
        assert_eq!(
            g.validate_activation(
                PlayerId(seat),
                g.obj(card),
                ActivatedAbilityIdentity::Printed { index: 0 }
            )
            .is_ok(),
            expected,
        );
    }
}
