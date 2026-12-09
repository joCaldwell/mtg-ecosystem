//! Fixed-count modal instants and sorceries from exact current-cut source on
//! private boards. Modes are announced first, only selections whose targets
//! can be chosen are offered, and the chosen modes run in printed order.
//! Every choice is checked for state validity and an exact snapshot round
//! trip; every finished resolution replays from its journal.
//! Pinned CR 601.2b-c, 608.2c, 700.2a, 700.2c-d:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Tiers;
use mtg_witness::{check, exec, record};

const AUSTERE_COMMAND: &str = record!("09cc8709-fe10-472a-b05c-e89f3523018d");
const INVOKE_THE_FIREMIND: &str = record!("2037659f-2efe-4321-afaf-961bbec35e9e");
const GRIXIS_CHARM: &str = record!("387ae7be-1cb5-4ae8-bb63-edf4941945a9");
const FAREWELL: &str = record!("4eb813fd-2d5a-4b02-8193-662681ef4e7d");
const CLEANSING_NOVA: &str = record!("aff34f28-f707-4458-8af3-1bd5b13a6b10");

fn modal(raw: &str, board: &str) -> Game {
    assert!(
        mtg_witness::lower_tiers(raw, Tiers::EXECUTES)
            .modal_spell
            .is_some()
    );
    mtg_witness::setup(&[raw], board)
}

/// The offered mode masks of the pending mode decision, in offer order.
fn offered(d: &Decision<Rules>) -> Vec<u8> {
    d.candidates
        .iter()
        .map(|c| match c {
            Candidate::Modes { mask, .. } => *mask,
            other => panic!("non-mode candidate {other:?}"),
        })
        .collect()
}

/// Cast card 0 for seat 0 and answer the mode decision with `mask`, after
/// checking that exactly `masks` were offered.
fn cast_modes(g: &mut Game, masks: &[u8], mask: u8) {
    exec(g, "cast 0");
    let d = g.expect_decision(0, Reason::ChooseModes);
    assert!(matches!(d.shape, Shape::Pick { .. }), "{d:?}");
    assert_eq!(offered(&d), masks);
    let chosen = d
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Modes { mask: m, .. } if *m == mask))
        .unwrap();
    g.reply(&d, d.pick_one(chosen).unwrap());
}

#[test]
fn fixed_count_modes_offer_distinct_combinations_and_resolve_only_selected_modes() {
    let nova = "0H Cleansing Nova; 0B Plains*5; 1B Grizzly Bears; 1B Sol Ring; libs Island*2";
    for (raw, board, masks, mask, payment, expected) in [
        (
            CLEANSING_NOVA,
            nova,
            &[1, 2][..],
            1,
            "1,2,3,4,5",
            "zone 0=G0; zone 6=G1; zone 7=B",
        ),
        (
            CLEANSING_NOVA,
            nova,
            &[1, 2][..],
            2,
            "1,2,3,4,5",
            "zone 0=G0; zone 6=B; zone 7=G1",
        ),
        (
            AUSTERE_COMMAND,
            "0H Austere Command; 0B Plains*6; 1B Sol Ring; 1B Glorious Anthem; \
             1B Grizzly Bears; 1B Colossal Dreadmaw; libs Island*2",
            &[3, 5, 6, 9, 10, 12][..],
            5,
            "1,2,3,4,5,6",
            "zone 7=G1; zone 8=B; zone 9=G1; zone 10=B",
        ),
    ] {
        let mut g = modal(raw, board);
        cast_modes(&mut g, masks, mask);
        exec(&mut g, &format!("pay {payment}; settle"));
        check(&g, expected);
    }
}

/// Grixis Charm: a mode whose target cannot be chosen cannot be chosen
/// (CR 700.2a); the chosen mode's target is announced after the modes
/// (CR 601.2c, 700.2c) and the opponent sees the announced modes.
#[test]
fn grixis_charm_offers_only_targetable_modes_and_targets_after_them() {
    let board = "0H Grixis Charm; 0B Island; 0B Swamp; 0B Mountain";
    let mut g = modal(GRIXIS_CHARM, &format!("{board}; libs Island*2"));
    exec(&mut g, "cast 0");
    let d = g.expect_decision(0, Reason::ChooseModes);
    assert_eq!(offered(&d), [0b001, 0b100]);

    let mut g = modal(
        GRIXIS_CHARM,
        &format!("{board}; 1B Grizzly Bears; libs Island*2"),
    );
    cast_modes(&mut g, &[0b001, 0b010, 0b100], 0b010);
    let bears = g.obj(4);
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    assert_restorable(&g);
    assert_eq!(g.state.rules.stack.last().unwrap().mode_mask, Some(0b010));
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(1), Budget::unlimited())
    else {
        panic!("missing observation");
    };
    assert_eq!(o.view.stack.last().unwrap().mode_mask, Some(0b010));
    assert_eq!(d.candidates, [Candidate::Object { object: bears }], "{d:?}");
    g.reply(
        &d,
        d.pick_one(&Candidate::Object { object: bears }).unwrap(),
    );
    exec(&mut g, "pay 1,2,3; settle");
    check(&g, "zone 4=G1");
}

/// Farewell: "Choose one or more —" offers every nonempty set of its four
/// modes, and performs exactly the chosen ones.
#[test]
fn farewell_offers_every_nonempty_set_of_modes() {
    let mut g = modal(
        FAREWELL,
        "0H Farewell; 0B Plains*6; 1B Grizzly Bears; 1B Sol Ring; 1G Lightning Bolt; libs Island*2",
    );
    cast_modes(&mut g, &(1..16).collect::<Vec<u8>>(), 0b1010);
    exec(&mut g, "pay 1,2,3,4,5,6; settle");
    check(&g, "zone 7=E; zone 8=B; zone 9=E");
}

/// Invoke the Firemind: modes are announced before X (CR 601.2b), and the
/// chosen mode reads the announced X.
#[test]
fn invoke_the_firemind_announces_modes_before_x() {
    for (mask, targets, expected) in [
        (0b01, "", "hand 0=2; life 1=40"),
        (0b10, "t p1;", "hand 0=0; life 1=38"),
    ] {
        let mut g = modal(
            INVOKE_THE_FIREMIND,
            "0H Invoke the Firemind; 0B Island*2; 0B Mountain*3",
        );
        cast_modes(&mut g, &[0b01, 0b10], mask);
        g.expect_decision(0, Reason::AnnounceX);
        exec(&mut g, &format!("x 2; {targets} pay 1,2,3,4,5; settle"));
        check(&g, expected);
    }
}
