//! CR 402.3, 608.2d, 701.9b, 701.20a, 701.20e: a choice among the cards of
//! an inspected hand ("you choose a nonland card from it") binds the chosen
//! cards, and "that player discards that card" discards only those still in
//! that hand (CR 609.3). A reveal shows the hand to every seat; a look shows
//! it to the looker alone. A player who leaves the game while the choice is
//! pending takes its cards along, and none of them is offered (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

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
    board(cards).seats(4)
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
    for seat in 0..4 {
        assert_eq!(shown(&g, seat), 2, "seat {seat} does not see the reveal");
    }
    answer(&mut g, 0, Reason::ResolveObjectChoice, &[bears]);
    settle(&mut g);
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
}

/// CR 608.2d: with no nonland card in the hand there is nothing to choose,
/// so nothing is asked or discarded.
#[test]
fn distress_over_a_hand_of_lands_asks_nothing() {
    let mut g = Game::with_trace(
        four(&[DISTRESS])
            .permanent_or_hand("Distress", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .card("Forest", 1, 1, HAND)
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    target_player(&mut g, 1);
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 3)), Some(HAND));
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
    let mut board = four(&[EXTORTION]).permanent_or_hand("Extortion", 0, 0, true);
    for _ in 0..5 {
        board = board.permanent_or_hand("Swamp", 0, 0, false);
    }
    let mut g = Game::with_trace(
        board
            .card("Forest", 1, 1, HAND)
            .card("Island", 1, 1, HAND)
            .card("Plains", 1, 1, HAND)
            .prepare(),
        TraceMode::Detailed,
    );
    Driver::cast(&mut g, CardId(0));
    target_player(&mut g, 1);
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    g
}

/// CR 402.3, 701.20e, 608.2d: Extortion's look is the caster's alone; it
/// asks about one card at a time until two are chosen, and that player
/// discards both.
#[test]
fn extortion_discards_up_to_two_privately_chosen_cards() {
    let mut g = extortion();
    for _ in 0..2 {
        let d = next_choice(&mut g);
        assert_eq!(
            (d.player, &d.reason),
            (PlayerId(0), &Reason::OptionalEffect)
        );
        assert_eq!(shown(&g, 0), 3, "the looker sees the hand");
        // CR 402.3: seat 1 sees its own hand; the other seats see nothing.
        for seat in 2..4 {
            assert_eq!(shown(&g, seat), 0, "seat {seat} saw the hand");
        }
        let accept = d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap();
        g.respond(d.player, d.id, accept).unwrap();
    }
    settle(&mut g);
    let zones: Vec<_> = (6..9)
        .map(|card| g.zone(Driver::object(&g, card)))
        .collect();
    assert_eq!(zones.iter().filter(|z| **z == Some(GRAVEYARD)).count(), 2);
    assert_eq!(zones.iter().filter(|z| **z == Some(HAND)).count(), 1);
}

/// CR 800.4a, 608.2d: when the target concedes during the choice, its hand
/// leaves the game. The kernel offers none of those cards (the query) and
/// passes over each without an answer (the execution); the card already
/// chosen is gone, so nothing is discarded (CR 609.3).
#[test]
fn extortion_offers_no_card_that_left_the_game() {
    let mut g = extortion();
    optional(&mut g, 0, true);
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect)
    );
    g.concede(PlayerId(1)).unwrap();
    settle(&mut g);
    assert!(!g.is_live(PlayerId(1)));
    assert!(
        g.state
            .rules
            .objects
            .values()
            .all(|object| object.zone != HAND && object.zone != GRAVEYARD),
        "a departed card stayed or was discarded"
    );
}
