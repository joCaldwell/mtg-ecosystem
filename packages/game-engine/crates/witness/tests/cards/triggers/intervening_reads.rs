//! Intervening "if" reads lowered by the shared condition lowerer: the
//! event player's hand size, the permanent cards in the controller's
//! graveyard and the source's derived facts (CR 110.4a, 603.4, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const HELLFIRE_MONGREL: &str = record!("633a0919-9ac3-4645-8f0b-3f00c198db79");
const STINGING_CAVE_CRAWLER: &str = record!("a9a35c77-637f-4d56-afa2-6c8a4ded4838");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const EMERGENT_HAUNTING: &str = record!("9f4d0133-0ecc-4498-8a47-4906321faae2");
const OPALESCENCE: &str = record!("59489b46-9d02-4f3c-bcd0-884e7605e9a5");
const VEDALKEN_ORRERY: &str = record!("60d640a4-032b-4279-ac75-8f200ca776fb");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");

fn haunting_board(cards: &[&str]) -> Board {
    let mut definitions = compiled(&[EMERGENT_HAUNTING], true);
    definitions.extend(compiled(cards, false));
    Board::new(catalog_with(definitions), "emergent-haunting-source-read")
        .seats(4)
        .step(TurnStep::PrecombatMain)
        .permanent_or_hand("Emergent Haunting", 0, 0, false)
}

/// CR 603.4, 611.2a, 613.1d: the original noncreature enchantment passes
/// both checks. After becoming a creature it stays one through every seat's
/// turn and fails the next end-step check even with no spell cast from hand.
#[test]
fn emergent_haunting_reads_the_sources_type_across_turns() {
    // Each of the four seats has six Islands in its library.
    let mut g = Game::with_trace(prepare(haunting_board(&[])), TraceMode::Detailed);
    let haunting = Driver::object(&g, 0);
    assert_eq!(g.state.rules.active, Some(PlayerId(0)));
    let first_turn = g.state.rules.turn.number;
    let before = g.characteristics(haunting).unwrap();
    assert!(before.has_type(CardKind::Enchantment));
    assert!(!before.has_type(CardKind::Creature));

    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.turn.step, TurnStep::End);
    assert_eq!(intervening(&g, haunting), [(true, true)]);
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(intervening(&g, haunting), [(true, true), (false, true)]);

    for offset in 1u8..=4 {
        drive(&mut g, &[], |g| {
            g.state.rules.turn.number == first_turn + u64::from(offset)
                && g.state.rules.turn.step == TurnStep::End
                && g.state.rules.stack.is_empty()
        });
        assert_eq!(g.state.rules.active, Some(PlayerId(offset % 4)));
        let facts = g.characteristics(haunting).unwrap();
        assert!(facts.has_type(CardKind::Enchantment));
        assert!(facts.has_type(CardKind::Creature));
        assert_eq!(facts.power, Some(3.into()));
        let expected_checks = if offset == 4 { 3 } else { 2 };
        assert_eq!(intervening(&g, haunting).len(), expected_checks);
    }
    assert_eq!(
        intervening(&g, haunting),
        [(true, true), (false, true), (true, false)]
    );
    assert_recoverable((&g).into());
}

/// CR 603.4, 608.2h: Opalescence changes the live source while the
/// trigger waits. Disenchant instead leaves the source's noncreature
/// enchantment facts available to the second check.
#[test]
fn emergent_haunting_rechecks_current_or_last_known_type() {
    for (response, mana, departed) in [
        ("Opalescence", &[3, 4, 5, 6][..], false),
        ("Disenchant", &[3, 4][..], true),
    ] {
        let mut setup = haunting_board(&[OPALESCENCE, VEDALKEN_ORRERY, DISENCHANT])
            .permanent_or_hand(response, 1, 1, true)
            .permanent_or_hand("Vedalken Orrery", 1, 1, false);
        for _ in 0..4 {
            setup = setup.permanent_or_hand("Plains", 1, 1, false);
        }
        // Each of the four seats has six Islands in its library.
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let haunting = Driver::object(&g, 0);
        drive(&mut g, &[], triggered);
        assert_eq!(intervening(&g, haunting), [(true, true)]);
        Driver::pass(&mut g);
        assert_eq!(Driver::request(&mut g, 1).player, PlayerId(1));
        Driver::cast(&mut g, CardId(1));
        if departed {
            Driver::pick_object(&mut g, haunting);
        }
        Driver::pay(&mut g, mana);
        drive(&mut g, &[], triggered);
        assert_eq!(g.state.rules.stack.len(), 1);
        if departed {
            let card = Driver::object(&g, 0);
            assert_ne!(card, haunting);
            assert_eq!(g.zone(card), Some(Zone::Graveyard { owner: PlayerId(0) }));
        } else {
            let facts = g.characteristics(haunting).unwrap();
            assert!(facts.has_type(CardKind::Creature));
            assert_eq!(facts.power, Some(2.into()));
        }
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(intervening(&g, haunting), [(true, true), (false, departed)]);
        assert_recoverable((&g).into());
    }
}

fn opponent_upkeep(g: &Game) -> bool {
    g.state.rules.active == Some(PlayerId(1)) && g.state.rules.turn.step == TurnStep::Upkeep
}

/// Hellfire Mongrel: "At the beginning of each opponent's upkeep, if that
/// player has two or fewer cards in hand, this creature deals 2 damage to
/// that player." The read is the upkeep player's hand, not its controller's
/// (empty) one. CR 603.4: a card reaching that hand while the trigger waits
/// makes the resolution check fail.
#[test]
fn hellfire_mongrel_reads_the_upkeep_players_hand_at_both_checks() {
    for cards in [2, 3] {
        let mut setup = board(&[HELLFIRE_MONGREL], TurnStep::End).permanent_or_hand(
            "Hellfire Mongrel",
            0,
            0,
            false,
        );
        for _ in 0..cards {
            setup = setup.permanent_or_hand("Island", 1, 1, true);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let mongrel = Driver::object(&g, 0);
        let before = life(&g, 1);
        drive(&mut g, &[], opponent_upkeep);
        assert_eq!(hand(&g, 0), 0);
        assert_eq!(hand(&g, 1), cards);
        assert_eq!(triggered(&g), cards == 2, "{cards} cards");
        if cards == 3 {
            assert_eq!(intervening(&g, mongrel), [(true, false)]);
            assert_recoverable((&g).into());
            continue;
        }
        // Restore across the pending trigger, at quanta 1 and u64::MAX.
        checked(&g);
        assert_recoverable((&g).into());

        let mut grown = g.fork();
        let (drawn, _) = grown
            .state
            .rules
            .objects
            .iter()
            .find(|(_, o)| o.zone == Zone::Library { owner: PlayerId(1) })
            .unwrap();
        let drawn = Driver::object(&grown, drawn.0);
        grown
            .commit_batch(
                BatchCause::Fixture,
                EventGroup::Occurrence {
                    proposed: ProposedEvent::Move {
                        object: drawn,
                        destination: Zone::Hand { owner: PlayerId(1) },
                    },
                },
            )
            .unwrap();
        grown.validate_state().unwrap();
        assert_eq!(hand(&grown, 1), 3);
        drive(&mut grown, &[], |g| g.state.rules.stack.is_empty());
        grown.validate_state().unwrap();
        assert_eq!(life(&grown, 1), before);

        settle(&mut g);
        assert_eq!(intervening(&g, mongrel), [(true, true), (false, true)]);
        assert_eq!(life(&g, 1), plus(&before, -2));
        assert_recoverable((&g).into());
    }
}

/// Stinging Cave Crawler: "Descend 4 — Whenever this creature attacks, if
/// there are four or more permanent cards in your graveyard, you draw a card
/// and you lose 1 life." CR 110.4a: a planeswalker card is a permanent card,
/// so Jace Beleren makes the fourth; an instant card does not.
#[test]
fn descend_counts_a_planeswalker_card_as_a_permanent_card() {
    for (fourth, fires) in [("Jace Beleren", true), ("Lightning Bolt", false)] {
        let mut definitions = compiled(&[STINGING_CAVE_CRAWLER], true);
        definitions.extend(compiled(&[JACE_BELEREN], false));
        let mut setup = board_with(definitions, TurnStep::BeginningCombat).permanent_or_hand(
            "Stinging Cave Crawler",
            0,
            0,
            false,
        );
        for name in ["Forest", "Island", "Grizzly Bears", fourth] {
            setup = setup.card(name, 0, 0, Zone::Graveyard { owner: PlayerId(0) });
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let crawler = Driver::object(&g, 0);
        let (cards, before) = (hand(&g, 0), life(&g, 0));
        drive(&mut g, &[crawler], |g| {
            g.state.rules.turn.step == TurnStep::DeclareAttackers
                && matches!(g.state.rules.frame, Frame::Priority)
        });
        assert_eq!(triggered(&g), fires, "{fourth}");
        assert_eq!(intervening(&g, crawler)[0], (true, fires));
        if fires {
            checked(&g);
            settle(&mut g);
            assert_eq!(hand(&g, 0), cards + 1);
            assert_eq!(life(&g, 0), plus(&before, -1));
        }
        assert_recoverable((&g).into());
    }
}
