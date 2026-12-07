//! The pre-event battlefield appearance remains the condition's operand
//! at resolution, even after the card changes zones again (CR 400.7,
//! 603.4, 603.10a, 700.4).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const SLAYERS_PLATE: &str = record!("05004b4a-2e2c-4a88-a994-8576684fb64a");
const DEATHKNELL_BERSERKER: &str = record!("4658ae19-d203-4c12-b56e-42cd8f0db91d");
const WEATHERSEED_TOTEM: &str = record!("5d19c68d-6eb8-4b34-9f31-c26931e59670");
const RIVER_HERALDS_BOON: &str = record!("682eb224-cab4-4829-810b-72e63a9ceb5d");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const A: PlayerId = PlayerId(0);
const GRAVEYARD: Zone = Zone::Graveyard { owner: A };

fn departure_board(cards: &[&str]) -> Board {
    board(cards, TurnStep::PrecombatMain).seats(4)
}

fn cast_at(g: &mut Game, card: u32, target: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, target);
    Driver::pay(g, lands);
}

/// Slayer's Plate reads the subtype of the equipped creature at departure.
/// Cremate moves the graveyard incarnation while that trigger waits.
#[test]
fn slayers_plate_reads_the_equipped_creatures_departure() {
    for (name, human) in [("Azure Mage", true), ("Grizzly Bears", false)] {
        let mut board = departure_board(&[SLAYERS_PLATE, CREMATE])
            .permanent_or_hand("Slayer's Plate", 0, 0, false)
            .permanent_or_hand(name, 0, 0, false)
            .permanent_or_hand("Murder", 0, 0, true)
            .permanent_or_hand("Cremate", 0, 0, true);
        for _ in 0..4 {
            board = board.permanent_or_hand("Swamp", 0, 0, false);
        }
        // A, B, C and D each have six Islands in their library.
        let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
        let plate = Driver::object(&g, 0);
        let host = Driver::object(&g, 1);
        let first_turn = g.state.rules.turn.number;
        assert_eq!(g.active_player(), Some(A));
        assert_eq!(g.characteristics(host).unwrap().has_subtype("Human"), human);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: plate,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pick_object(&mut g, host);
        Driver::pay(&mut g, &[4, 5, 6]);
        settle(&mut g);
        assert_eq!(
            g.current(plate).unwrap().attached_to,
            Some(AttachmentHost::Object(host))
        );

        for offset in 1u8..=4 {
            drive(&mut g, &[], |g| {
                g.state.rules.turn.number == first_turn + u64::from(offset)
                    && g.state.rules.turn.step == TurnStep::PrecombatMain
            });
            assert_eq!(g.active_player(), Some(PlayerId(offset % 4)));
            assert_eq!(
                g.current(plate).unwrap().attached_to,
                Some(AttachmentHost::Object(host))
            );
            assert!(intervening(&g, plate).is_empty());
        }

        cast_at(&mut g, 2, host, &[4, 5, 6]);
        drive(&mut g, &[], |g| g.zone(host).is_none());
        let grave_card = Driver::object(&g, 1);
        assert_ne!(grave_card, host);
        assert_eq!(g.zone(grave_card), Some(GRAVEYARD));
        assert_eq!(g.current(plate).unwrap().attached_to, None);
        assert_eq!(intervening(&g, plate), [(true, human)]);
        assert_eq!(triggered(&g), human);
        if human {
            assert_recoverable((&g).into());
            cast_at(&mut g, 3, grave_card, &[7]);
            drive(&mut g, &[], triggered);
            assert_eq!(g.zone(grave_card), None);
            assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
            assert_eq!(intervening(&g, plate), [(true, true)]);
            assert_recoverable((&g).into());
            settle(&mut g);
            assert_eq!(intervening(&g, plate), [(true, true), (false, true)]);
            assert_eq!(g.state.rules.tokens.len(), 1);
            let token = g.state.rules.tokens.keys().next().unwrap();
            let facts = g.characteristics(Driver::object(&g, token.0)).unwrap();
            assert!(facts.has_subtype("Spirit"));
        } else {
            assert!(g.state.rules.tokens.is_empty());
        }
        assert_recoverable((&g).into());
    }
}

/// Deathknell Berserker's pre-death power is exactly 3 with the counter and
/// 2 without it. The new graveyard card has printed power 2 in either case.
#[test]
fn deathknell_berserker_reads_power_before_its_death() {
    for boosted in [false, true] {
        // A, B, C and D each have six Islands in their library.
        let mut g = Game::with_trace(
            prepare(
                departure_board(&[DEATHKNELL_BERSERKER, RIVER_HERALDS_BOON])
                    .permanent_or_hand("Deathknell Berserker", 0, 0, false)
                    .permanent_or_hand("Murder", 0, 0, true)
                    .permanent_or_hand("River Heralds' Boon", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let creature = Driver::object(&g, 0);
        if boosted {
            Driver::cast(&mut g, CardId(2));
            let d = Driver::request(&mut g, u64::MAX);
            let Answer::Pick { mut picks } = d.targets(vec![creature]) else {
                panic!("expected targets for River Heralds' Boon");
            };
            picks.resize(2, vec![]);
            g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
            Driver::pay(&mut g, &[3, 4]);
            settle(&mut g);
        }
        assert_eq!(
            g.characteristics(creature).unwrap().power,
            Some(if boosted { 3 } else { 2 }.into())
        );
        cast_at(&mut g, 1, creature, &[5, 6, 7]);
        drive(&mut g, &[], |g| g.zone(creature).is_none());
        let grave_card = Driver::object(&g, 0);
        assert_ne!(grave_card, creature);
        assert_eq!(g.zone(grave_card), Some(GRAVEYARD));
        assert_eq!(g.characteristics(grave_card).unwrap().power, Some(2.into()));
        assert_eq!(intervening(&g, creature), [(true, boosted)]);
        assert_eq!(triggered(&g), boosted);
        assert_recoverable((&g).into());
        settle(&mut g);
        if boosted {
            assert_eq!(intervening(&g, creature), [(true, true), (false, true)]);
            assert_eq!(g.state.rules.tokens.len(), 1);
            let token = g.state.rules.tokens.keys().next().unwrap();
            let facts = g.characteristics(Driver::object(&g, token.0)).unwrap();
            assert!(facts.has_subtype("Zombie") && facts.has_subtype("Berserker"));
        } else {
            assert_eq!(intervening(&g, creature), [(true, false)]);
            assert!(g.state.rules.tokens.is_empty());
        }
        assert_recoverable((&g).into());
    }
}

/// Weatherseed Totem's event matches both artifacts put into a graveyard.
/// Only the animated artifact's departure satisfies the condition. The
/// effect returns the distinct graveyard incarnation to its owner's hand.
#[test]
fn weatherseed_totem_distinguishes_its_departure_and_successor() {
    for animated in [false, true] {
        let mut board = departure_board(&[WEATHERSEED_TOTEM])
            .permanent_or_hand("Weatherseed Totem", 0, 0, false)
            .permanent_or_hand("Shatter", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false);
        for _ in 0..5 {
            board = board.permanent_or_hand("Forest", 0, 0, false);
        }
        // A, B, C and D each have six Islands in their library.
        let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
        let totem = Driver::object(&g, 0);
        if animated {
            Driver::action(
                &mut g,
                Action::ActivateAbility {
                    object: totem,
                    ability: ActivatedAbilityIdentity::Printed { index: 0 },
                },
            );
            Driver::pay(&mut g, &[4, 5, 6, 7, 8]);
            settle(&mut g);
        }
        assert_eq!(
            g.characteristics(totem)
                .unwrap()
                .has_type(CardKind::Creature),
            animated
        );
        cast_at(&mut g, 1, totem, &[2, 3]);
        drive(&mut g, &[], |g| g.zone(totem).is_none());
        let grave_card = Driver::object(&g, 0);
        assert_ne!(grave_card, totem);
        assert_eq!(g.zone(grave_card), Some(GRAVEYARD));
        assert!(
            !g.characteristics(grave_card)
                .unwrap()
                .has_type(CardKind::Creature)
        );
        assert_eq!(intervening(&g, totem), [(true, animated)]);
        assert_eq!(triggered(&g), animated);
        assert_recoverable((&g).into());
        settle(&mut g);
        if animated {
            let hand_card = Driver::object(&g, 0);
            assert_ne!(hand_card, grave_card);
            assert_eq!(g.zone(hand_card), Some(Zone::Hand { owner: A }));
            assert_eq!(intervening(&g, totem), [(true, true), (false, true)]);
        } else {
            assert_eq!(g.zone(grave_card), Some(GRAVEYARD));
            assert_eq!(intervening(&g, totem), [(true, false)]);
        }
        assert_recoverable((&g).into());
    }
}
