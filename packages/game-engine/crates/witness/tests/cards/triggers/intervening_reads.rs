//! Intervening "if" reads lowered by the shared condition lowerer: the
//! event player's hand size and the permanent cards in the controller's
//! graveyard (CR 110.4a, 603.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/phase1-r7/",
            "1e77a2cb5ce30388f5497b3c179642728ef0c75a2e6baaf48ee83b99686b9e42/",
            $id,
            ".json"
        ))
    };
}

const HELLFIRE_MONGREL: &str = r7!("633a0919-9ac3-4645-8f0b-3f00c198db79");
const STINGING_CAVE_CRAWLER: &str = r7!("a9a35c77-637f-4d56-afa2-6c8a4ded4838");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");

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
