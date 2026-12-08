//! CR 202.3e, 601.2i, 700.6, 702.37c, 708.5: match a committed cast
//! using its stack appearance and announced mana value.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::{canonical, digest, strict_read};
use mtg_core::{HistoryId, Snapshot};

const PROWLER: &str = record!("d9c0e089-92ca-4fbd-9ddd-1802ac3553c9");
const SNAPPER: &str = record!("f826ac35-7dde-414c-94ec-0bdfe04327b4");
const GADWICK: &str = record!("c7530ecd-e22f-41e7-a76b-de32809901c8");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const LEGENDARY_ARTIFACT: &str = record!("2ffb38ec-5852-4e91-85a5-cfccd1f23556");

const DISCIPLE: &str = record!("0f052d9f-5a40-4eb9-9d8a-e01dec1db191");
const JHOIRA: &str = record!("c803b788-4213-4fab-b841-7e5bbf66088e");

fn stacked_triggers(game: &Game) -> usize {
    game.state
        .rules
        .stack
        .iter()
        .filter(|entry| matches!(entry.kind, StackKind::Triggered { .. }))
        .count()
}

#[test]
fn cast_predicates_use_announced_x_and_survive_countering_the_spell() {
    for x in [0, 1, 2] {
        let mut setup = board(
            &[PROWLER, SNAPPER, GADWICK, COUNTERSPELL],
            TurnStep::PrecombatMain,
        )
        .permanent_or_hand("Stormkeld Prowler", 0, 0, false)
        .permanent_or_hand("Thunderous Snapper", 0, 0, false)
        .permanent_or_hand("Gadwick, the Wizened", 0, 0, true)
        .permanent_or_hand("Counterspell", 1, 1, true);
        for player in [0, 0, 0, 0, 0, 1, 1] {
            setup = setup.permanent_or_hand("Island", player, player, false);
        }
        let mut game = Game::new(prepare(setup));
        Driver::cast(&mut game, CardId(2));
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::AnnounceX);
        Driver::answer(
            &mut game,
            1,
            Answer::Number {
                value: i64::from(x).into(),
            },
        );
        Driver::pay(&mut game, &(4..7 + x).collect::<Vec<_>>());

        let decision = Driver::request(&mut game, 1);
        if x < 2 {
            assert_eq!(decision.reason, Reason::Priority);
            assert_eq!(stacked_triggers(&game), 0);
            assert_recoverable((&game).into());
            continue;
        }

        assert_eq!(decision.reason, Reason::OrderTriggers);
        assert_eq!(decision.candidates.len(), 2);
        assert_recoverable((&game).into());
        Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(stacked_triggers(&game), 2);
        assert_recoverable((&game).into());

        let spell = game.state.rules.stack[0].id;
        Driver::pass(&mut game);
        Driver::cast(&mut game, CardId(3));
        let decision = Driver::request(&mut game, 1);
        let answer = decision
            .pick_one(&Candidate::Stack { stack: spell })
            .unwrap();
        game.respond(decision.player, decision.id, answer).unwrap();
        Driver::pay(&mut game, &[9, 10]);
        drive(&mut game, &[], |game| {
            game.zone(Driver::object(game, 2)) == Some(Zone::Graveyard { owner: PlayerId(0) })
        });
        assert_eq!(stacked_triggers(&game), 2);
        assert_recoverable((&game).into());

        let mut forged: Snapshot = strict_read(&game.snapshot().unwrap()).unwrap();
        let row = forged
            .state
            .rules
            .history
            .records
            .iter_mut()
            .find(|row| row.id == HistoryId::Cast(spell))
            .unwrap();
        let HistoryFact::Cast { cast } = &mut row.fact else {
            panic!("cast receipt");
        };
        assert_eq!(cast.mana_value, 5.into());
        cast.mana_value = 4.into();
        forged.state_sha256 = digest(&forged.state).unwrap();
        let error = Game::restore(game.prepared.as_ref().clone(), &canonical(&forged).unwrap())
            .err()
            .expect("restored trigger from a cast below its threshold");
        assert!(
            error.contains("snapshot trigger event witness invariant"),
            "{error}"
        );

        settle(&mut game);
        assert_eq!(hand(&game, 0), 1);
        let prowler = game.characteristics(Driver::object(&game, 0)).unwrap();
        assert_eq!(prowler.power, Some(4.into()));
    }
}

#[test]
fn cast_predicates_handle_the_historic_union_once_per_ability() {
    for (card, lands, expected) in [
        ("Grizzly Bears", &[3, 4][..], 0),
        ("Sol Ring", &[5][..], 2),
        ("Tarrian's Soulcleaver", &[5][..], 2),
        ("The Birth of Meletis", &[5, 6][..], 2),
    ] {
        let mut game = Game::new(prepare(
            board(
                &[DISCIPLE, JHOIRA, LEGENDARY_ARTIFACT],
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Serra Disciple", 0, 0, false)
            .permanent_or_hand("Jhoira, Weatherlight Captain", 0, 0, false)
            .permanent_or_hand(card, 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
        ));
        Driver::cast(&mut game, CardId(2));
        Driver::pay(&mut game, lands);
        let choice = Driver::request(&mut game, 1);
        if expected == 0 {
            assert_eq!(choice.reason, Reason::Priority);
            assert_eq!(stacked_triggers(&game), 0);
        } else {
            assert_eq!(choice.reason, Reason::OrderTriggers);
            assert_eq!(choice.candidates.len(), expected);
        }
        assert_recoverable((&game).into());
    }
}
