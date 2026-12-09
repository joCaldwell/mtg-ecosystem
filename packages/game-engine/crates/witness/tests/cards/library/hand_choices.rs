//! CR 402.3, 608.2d, 701.9b, 701.20a, 701.20e: a choice among the cards of
//! an inspected hand ("you choose a nonland card from it") binds the chosen
//! cards, and "that player discards that card" discards only those still in
//! that hand (CR 609.3). A reveal shows the hand to every seat; a look shows
//! it to the looker alone. A player who leaves the game while the choice is
//! pending takes its cards along, and none of them is offered (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_core::HistoryFact;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

/// "Target player reveals their hand. You choose a nonland card from it.
/// That player discards that card." (a sorcery, {B}{B})
const DISTRESS: &str = record!("7bb1b48b-aa6b-4064-9355-c43b0f509388");
/// "Look at target player's hand and choose up to two cards from it. That
/// player discards those cards." (a sorcery, {3}{B}{B})
const EXTORTION: &str = record!("8841fdb9-0565-4ef5-814c-293c14242741");
/// "Target opponent reveals their hand. You choose a nonland card from it
/// and exile that card." (a sorcery, {W}{B})
const CASTIGATE: &str = record!("28a972a6-cf67-4ee3-aa91-f7b2549f6c48");

const HAND: Zone = Zone::Hand { owner: PlayerId(1) };
const GRAVEYARD: Zone = Zone::Graveyard { owner: PlayerId(1) };

fn four(cards: &[&str]) -> Board {
    board(cards)
}

fn target_player(g: &mut Game, player: u8) {
    let d = Driver::request(g, 1);
    let answer = d
        .pick_one(&Candidate::Player {
            player: PlayerId(player),
        })
        .unwrap();
    g.respond(d.player, d.id, answer).unwrap();
}

/// The cards of seat 1's hand whose identity `seat` sees now.
fn shown(g: &Game, seat: u8) -> usize {
    observation(g, seat)
        .view
        .objects
        .iter()
        .filter(|object| object.zone == HAND)
        .count()
}

#[test]
fn hand_inspections_and_effect_discard_hide_physical_card_order() {
    const GRIMOIRE: &str = record!("ef809e99-34a2-4471-8269-f56bf8037686");
    for (spell, record, cost) in [("Distress", DISTRESS, 2), ("Extortion", EXTORTION, 5)] {
        let [mut left, mut right] = [
            ["Forest", "Grizzly Bears", "Sol Ring"],
            ["Sol Ring", "Forest", "Grizzly Bears"],
        ]
        .map(|hand| {
            let mut fixture = four(&[record, GRIMOIRE]).permanent_or_hand(spell, 0, 0, true);
            for _ in 0..cost {
                fixture = fixture.permanent_or_hand("Swamp", 0, 0, false);
            }
            for name in hand {
                fixture = fixture.card(name, 1, 1, HAND);
            }
            fixture = fixture.permanent_or_hand("Geth's Grimoire", 0, 0, false);
            let mut game = Game::new(fixture.empty_libraries().prepare());
            Driver::cast(&mut game, CardId(0));
            target_player(&mut game, 1);
            Driver::pay(&mut game, &(1..=cost).collect::<Vec<_>>());
            game
        });
        let a = next_choice(&mut left);
        let b = next_choice(&mut right);
        let compare = |left: &Game, right: &Game| {
            for seat in [0, 2, 3] {
                assert_eq!(
                    observation(left, seat),
                    observation(right, seat),
                    "{spell}, seat {seat}"
                );
            }
        };
        compare(&left, &right);
        for (game, decision) in [(&mut left, a), (&mut right, b)] {
            let picks = if spell == "Distress" {
                vec![0]
            } else {
                vec![0, 1]
            };
            game.respond(
                decision.player,
                decision.id,
                Answer::Pick { picks: vec![picks] },
            )
            .unwrap();
            let next = Driver::request(game, 1);
            if spell == "Extortion" {
                assert_eq!(next.reason, Reason::OrderTriggers);
            } else {
                assert_eq!(next.reason, Reason::Priority);
            }
            assert_eq!(
                observation(game, 2)
                    .view
                    .objects
                    .iter()
                    .filter(|o| o.zone == GRAVEYARD)
                    .count(),
                if spell == "Distress" { 1 } else { 2 }
            );
        }
        compare(&left, &right);
        if spell == "Extortion" {
            for game in [&mut left, &mut right] {
                Driver::answer(game, 1, Answer::Order { order: vec![1, 0] });
                assert_eq!(Driver::request(game, 1).reason, Reason::Priority);
                assert_eq!(game.state.rules.stack.len(), 2);
                assert_recoverable((&*game).into());
            }
            compare(&left, &right);
        }
    }
}

/// CR 701.20a, 608.2d, 701.9b: Distress shows the hand to every seat, offers
/// only its nonland cards, and that player discards the chosen one.
#[test]
fn distress_discards_the_chosen_nonland_card() {
    let mut g = Game::with_trace(
        four(&[DISTRESS])
            .permanent_or_hand("Distress", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Forest", 1, 1, HAND)
            .card("Grizzly Bears", 1, 1, HAND)
            .empty_libraries()
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    target_player(&mut g, 1);
    Driver::pay(&mut g, &[1, 2]);
    let (forest, bears) = (Driver::object(&g, 3), Driver::object(&g, 4));
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::ResolveObjectChoice)
    );
    assert!(d.index(&Candidate::Object { object: forest }).is_none());
    let seen = crate::checked_decision_labels(&g, &d);
    let labels = seen.decision_context.unwrap().candidates;
    let [label] = labels.as_slice() else {
        panic!("expected a label for the sole nonland card");
    };
    let handle = g.handle_for(PlayerId(0), bears).unwrap();
    assert_eq!(label.text, "Grizzly Bears");
    assert!(!label.text.contains(&handle.0));
    assert_eq!(label.source, None);
    for seat in 0..4 {
        assert_eq!(shown(&g, seat), 2, "seat {seat} does not see the reveal");
        // CR 201.2: a revealed card's names publish with its identity.
        let mut names: Vec<_> = observation(&g, seat)
            .view
            .objects
            .into_iter()
            .filter(|object| object.zone == HAND)
            .map(|object| object.names)
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                Some(vec!["Forest".to_owned()]),
                Some(vec!["Grizzly Bears".to_owned()])
            ]
        );
        if seat != 0 {
            assert!(observation(&g, seat).decision_context.is_none());
        }
    }
    assert_recoverable_pending(&g);
    g.actual_journal = Some(Box::default());
    answer(&mut g, 0, Reason::ResolveObjectChoice, &[bears]);
    settle(&mut g);
    // CR 701.9a: an ordinary discard, not a cycle.
    let journal = g.actual_journal.take().unwrap();
    assert_eq!(
        journal
            .ledger
            .records
            .iter()
            .filter(|row| matches!(row.fact, HistoryFact::Discarded { cycled: false }))
            .count(),
        1
    );
    // CR 400.7: the discarded card is a new object in the graveyard.
    assert_eq!(g.zone(Driver::object(&g, 4)), Some(GRAVEYARD));
    assert_eq!(g.zone(forest), Some(HAND));
    // CR 402.3: once the reveal's instruction is done, the hand is hidden
    // again from every other seat, live and after a restore.
    let restored = Game::restore(g.prepared.as_ref().clone(), &g.snapshot().unwrap()).unwrap();
    for game in [&g, &restored] {
        assert_eq!(shown(game, 1), 1, "the owner sees their hand");
        for seat in [0, 2, 3] {
            assert_eq!(shown(game, seat), 0, "seat {seat} still sees the hand");
        }
    }
    assert_recoverable((&g).into());
}

/// CR 406.1: Castigate exiles the chosen card instead.
#[test]
fn castigate_exiles_the_chosen_card() {
    let mut g = Game::with_trace(
        four(&[CASTIGATE])
            .permanent_or_hand("Castigate", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Forest", 1, 1, HAND)
            .card("Grizzly Bears", 1, 1, HAND)
            .empty_libraries()
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    target_player(&mut g, 1);
    Driver::pay(&mut g, &[1, 2]);
    let bears = Driver::object(&g, 4);
    answer(&mut g, 0, Reason::ResolveObjectChoice, &[bears]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 4)), Some(Zone::Exile));
    assert_eq!(g.zone(Driver::object(&g, 3)), Some(HAND));
}

/// Extortion's board: seat 0 holds Extortion and five Swamps; seat 1 holds
/// three lands.
fn extortion() -> Game {
    extortion_over(&["Forest", "Island", "Plains"])
}

/// Extortion cast at seat 1, whose hand holds `hand`.
fn extortion_over(hand: &[&str]) -> Game {
    let mut board = four(&[EXTORTION]).permanent_or_hand("Extortion", 0, 0, true);
    for _ in 0..5 {
        board = board.permanent_or_hand("Swamp", 0, 0, false);
    }
    for card in hand {
        board = board.card(card, 1, 1, HAND);
    }
    let mut g = Game::with_trace(board.empty_libraries().prepare(), TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    target_player(&mut g, 1);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    g
}

/// CR 402.3, 701.20e, 608.2d: Extortion's look is the caster's alone; it
/// asks once for up to two of the hand's cards, and that player discards
/// both.
#[test]
fn extortion_discards_up_to_two_privately_chosen_cards() {
    let mut g = extortion();
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::ChooseInspected)
    );
    let hand: Vec<_> = (6..9).map(|card| Driver::object(&g, card)).collect();
    assert!(hand.iter().all(|id| offered(&d).contains(id)));
    assert_eq!(offered(&d).len(), hand.len());
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected one pick: {d:?}");
    };
    assert_eq!((slots[0].min, slots[0].max), (0, 2));
    assert_eq!(shown(&g, 0), 3, "the looker sees the hand");
    // CR 402.3: seat 1 sees its own hand; the other seats see nothing.
    for seat in 2..4 {
        assert_eq!(shown(&g, seat), 0, "seat {seat} saw the hand");
    }
    pick(&mut g, &d, &hand[..2]);
    settle(&mut g);
    let zones: Vec<_> = (6..9)
        .map(|card| g.zone(Driver::object(&g, card)))
        .collect();
    assert_eq!(zones.iter().filter(|z| **z == Some(GRAVEYARD)).count(), 2);
    assert_eq!(zones.iter().filter(|z| **z == Some(HAND)).count(), 1);
}
