//! CR 402.3, 608.2d, 701.9b, 701.20a, 701.20e: a choice among the cards of
//! an inspected hand ("you choose a nonland card from it") binds the chosen
//! cards, and "that player discards that card" discards only those still in
//! that hand (CR 609.3). A reveal shows the hand to every seat; a look shows
//! it to the looker alone. A player who leaves the game while the choice is
//! pending takes its cards along, and none of them is offered (CR 800.4a).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_core::HistoryFact;
use mtg_witness::{check, exec};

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

/// The cards of seat 1's hand whose identity `seat` sees now.
fn shown(g: &Game, seat: u8) -> usize {
    g.observe_seat(seat)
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
            let [a, b, c] = hand;
            let mut game = setup(&[record, GRIMOIRE], &format!("profile=r4-library-witness; empty; 0H {spell}; 0B Swamp*{cost}; 1H {a}; 1H {b}; 1H {c}; 0B Geth's Grimoire"));
            let pay = if cost == 2 { "1,2" } else { "1,2,3,4,5" };
            exec(&mut game, &format!("cast 0; t p1; pay {pay}"));
            game
        });
        let a = left.next_choice();
        let b = right.next_choice();
        let compare = |left: &Game, right: &Game| {
            for seat in [0, 2, 3] {
                assert_eq!(
                    left.observe_seat(seat),
                    right.observe_seat(seat),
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
            game.reply(&decision, Answer::Pick { picks: vec![picks] });
            let next = Driver::request(game, 1);
            if spell == "Extortion" {
                assert_eq!(next.reason, Reason::OrderTriggers);
            } else {
                assert_eq!(next.reason, Reason::Priority);
            }
            assert_eq!(
                game.observe_seat(2)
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
                check(&game, "stack=2");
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
    let mut g = setup(
        &[DISTRESS],
        "profile=r4-library-witness; empty; 0H Distress; 0B Swamp*2; 1H Forest; 1H Grizzly Bears",
    );
    exec(&mut g, "cast 0; t p1; pay 1,2");
    let (forest, bears) = (g.obj(3), g.obj(4));
    let d = g.next_choice();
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
        let mut names: Vec<_> = g
            .observe_seat(seat)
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
            assert!(g.observe_seat(seat).decision_context.is_none());
        }
    }
    assert_recoverable_pending(&g);
    g.actual_journal = Some(Box::default());
    answer(&mut g, 0, Reason::ResolveObjectChoice, &[bears]);
    exec(&mut g, "settle");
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
    assert_eq!(g.card_zone(4), Some(GRAVEYARD));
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
    let mut g = setup(
        &[CASTIGATE],
        "profile=r4-library-witness; empty; 0H Castigate; 0B Plains; 0B Swamp; 1H Forest; 1H Grizzly Bears",
    );
    exec(&mut g, "cast 0; t p1; pay 1,2");
    let bears = g.obj(4);
    answer(&mut g, 0, Reason::ResolveObjectChoice, &[bears]);
    exec(&mut g, "settle");
    check(&g, "zone 4=E; zone 3=H1");
}

/// CR 402.3, 701.20e, 608.2d: Extortion's look is the caster's alone; it
/// asks once for up to two of the hand's cards, and that player discards
/// both.
#[test]
fn extortion_discards_up_to_two_privately_chosen_cards() {
    let mut g = setup(
        &[EXTORTION],
        "profile=r4-library-witness; empty; 0H Extortion; 0B Swamp*5; 1H Forest; 1H Island; 1H Plains",
    );
    exec(&mut g, "cast 0; t p1; pay 1,2,3,4,5");
    let d = g.next_choice();
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::ChooseInspected)
    );
    let hand: Vec<_> = (6..9).map(|card| g.obj(card)).collect();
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
    exec(&mut g, "settle");
    check(&g, "zone 6=G1; zone 7=G1; zone 8=H1");
}
