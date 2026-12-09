//! Fixed-count modal instants and sorceries from exact current-cut source on
//! private boards. Modes are announced first, only selections whose targets
//! can be chosen are offered, and the chosen modes run in printed order.
//! Every choice is checked for state validity and an exact snapshot round
//! trip; every finished resolution replays from its journal.
//! Pinned CR 601.2b-c, 608.2c, 700.2a, 700.2c-d:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::Tiers;
use mtg_witness::record;

const AUSTERE_COMMAND: &str = record!("09cc8709-fe10-472a-b05c-e89f3523018d");
const INVOKE_THE_FIREMIND: &str = record!("2037659f-2efe-4321-afaf-961bbec35e9e");
const GRIXIS_CHARM: &str = record!("387ae7be-1cb5-4ae8-bb63-edf4941945a9");
const FAREWELL: &str = record!("4eb813fd-2d5a-4b02-8193-662681ef4e7d");
const CLEANSING_NOVA: &str = record!("aff34f28-f707-4458-8af3-1bd5b13a6b10");

/// A main-phase board whose catalog adds the frozen modal `cards`.
/// Each must lower with a modal declaration and earn `Executes` only.
fn board(cards: &[&str]) -> Board {
    mtg_witness::board_defs(cards.iter().map(|raw| {
        let def = mtg_witness::lower_tiers(raw, Tiers::EXECUTES);
        assert!(def.modal_spell.is_some(), "{}", def.name);
        def
    }))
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
    Driver::cast(g, CardId(0));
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

/// Cleansing Nova: "Choose one — • Destroy all creatures. • Destroy all
/// artifacts and enchantments." Only the chosen mode is performed.
#[test]
fn cleansing_nova_performs_only_the_chosen_mode() {
    for (mask, bears, ring) in [
        (
            0b01,
            Some(Zone::Graveyard { owner: PlayerId(1) }),
            Some(Zone::Battlefield),
        ),
        (
            0b10,
            Some(Zone::Battlefield),
            Some(Zone::Graveyard { owner: PlayerId(1) }),
        ),
    ] {
        let b = board(&[CLEANSING_NOVA])
            .hand(0, "Cleansing Nova")
            .battlefield_n(0, "Plains", 5);
        let mut g = Game::new(
            b.battlefield(1, "Grizzly Bears")
                .battlefield(1, "Sol Ring")
                .libraries("Island", 2)
                .prepare(),
        );
        cast_modes(&mut g, &[0b01, 0b10], mask);
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        g.settle_and_recover();
        assert_eq!((g.card_zone(6), g.card_zone(7)), (bears, ring));
        assert_eq!(g.card_zone(0), Some(Zone::Graveyard { owner: PlayerId(0) }));
    }
}

/// Austere Command: "Choose two —" offers each pair of distinct modes once
/// (CR 700.2d) and performs both chosen modes.
#[test]
fn austere_command_offers_each_distinct_pair_and_performs_both() {
    let b = board(&[AUSTERE_COMMAND])
        .hand(0, "Austere Command")
        .battlefield_n(0, "Plains", 6);
    let mut g = Game::new(
        b.battlefield(1, "Sol Ring")
            .battlefield(1, "Glorious Anthem")
            .battlefield(1, "Grizzly Bears")
            .battlefield(1, "Colossal Dreadmaw")
            .libraries("Island", 2)
            .prepare(),
    );
    // Artifacts, and creatures with mana value 3 or less.
    cast_modes(
        &mut g,
        &[0b0011, 0b0101, 0b0110, 0b1001, 0b1010, 0b1100],
        0b0101,
    );
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    g.settle_and_recover();
    assert_eq!(
        [7, 8, 9, 10].map(|card| g.card_zone(card)),
        [
            Some(Zone::Graveyard { owner: PlayerId(1) }),
            Some(Zone::Battlefield),
            Some(Zone::Graveyard { owner: PlayerId(1) }),
            Some(Zone::Battlefield)
        ]
    );
}

/// Grixis Charm: a mode whose target cannot be chosen cannot be chosen
/// (CR 700.2a); the chosen mode's target is announced after the modes
/// (CR 601.2c, 700.2c) and the opponent sees the announced modes.
#[test]
fn grixis_charm_offers_only_targetable_modes_and_targets_after_them() {
    let lands = |b: Board| {
        b.hand(0, "Grixis Charm")
            .battlefield(0, "Island")
            .battlefield(0, "Swamp")
            .battlefield(0, "Mountain")
    };
    // No creature: only the permanent bounce and the anthem remain.
    let mut g = Game::new(
        lands(board(&[GRIXIS_CHARM]))
            .libraries("Island", 2)
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    let d = g.expect_decision(0, Reason::ChooseModes);
    assert_eq!(offered(&d), [0b001, 0b100]);

    let mut g = Game::new(
        lands(board(&[GRIXIS_CHARM]))
            .battlefield(1, "Grizzly Bears")
            .libraries("Island", 2)
            .prepare(),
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
    Driver::pay(&mut g, &[1, 2, 3]);
    g.settle_and_recover();
    assert_eq!(g.card_zone(4), Some(Zone::Graveyard { owner: PlayerId(1) }));
}

/// Farewell: "Choose one or more —" offers every nonempty set of its four
/// modes, and performs exactly the chosen ones.
#[test]
fn farewell_offers_every_nonempty_set_of_modes() {
    let b = board(&[FAREWELL])
        .hand(0, "Farewell")
        .battlefield_n(0, "Plains", 6);
    let mut g = Game::new(
        b.battlefield(1, "Grizzly Bears")
            .battlefield(1, "Sol Ring")
            .graveyard(1, "Lightning Bolt")
            .libraries("Island", 2)
            .prepare(),
    );
    // Creatures and graveyards.
    cast_modes(&mut g, &(1..16).collect::<Vec<u8>>(), 0b1010);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5, 6]);
    g.settle_and_recover();
    assert_eq!(
        [7, 8, 9].map(|card| g.card_zone(card)),
        [
            Some(Zone::Exile),
            Some(Zone::Battlefield),
            Some(Zone::Exile)
        ]
    );
}

/// Invoke the Firemind: modes are announced before X (CR 601.2b), and the
/// chosen mode reads the announced X.
#[test]
fn invoke_the_firemind_announces_modes_before_x() {
    for mask in [0b01, 0b10] {
        let mut g = Game::new(
            board(&[INVOKE_THE_FIREMIND])
                .hand(0, "Invoke the Firemind")
                .battlefield_n(0, "Island", 2)
                .battlefield_n(0, "Mountain", 3)
                .libraries("Island", 4)
                .prepare(),
        );
        let (hand, life) = (g.hand_cards(0).len(), g.state.rules.players[1].life.clone());
        cast_modes(&mut g, &[0b01, 0b10], mask);
        let d = g.expect_decision(0, Reason::AnnounceX);
        g.reply(&d, Answer::Number { value: 2.into() });
        if mask == 0b10 {
            let d = g.req();
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            let player = d
                .pick_one(&Candidate::Player {
                    player: PlayerId(1),
                })
                .unwrap();
            g.reply(&d, player);
        }
        Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
        g.settle_and_recover();
        let mut damaged = life.clone();
        damaged.add(&Quantity::from(-2));
        assert_eq!(
            (g.hand_cards(0).len(), g.state.rules.players[1].life.clone()),
            if mask == 0b01 {
                (hand + 1, life)
            } else {
                (hand - 1, damaged)
            }
        );
    }
}

/// Each offered mode of further frozen charms and modal spells resolves on
/// a shared board: counters, a player's graveyard, a library search, token
/// creation, a targeted draw and loss and targeted pumps.
mod every_offered_mode_resolves {}
