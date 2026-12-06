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
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const AINOK: &str = record!("7a5dae5f-29ab-4996-b236-c754de8769bc");

const SKY_SCOURER: &str = record!("d816df03-c79b-4c63-913f-41b38afc173c");
const SENTINEL: &str = record!("86ae05d6-f1ba-456d-bbc0-f35cd0d0537d");
const DISCIPLE: &str = record!("0f052d9f-5a40-4eb9-9d8a-e01dec1db191");
const JHOIRA: &str = record!("c803b788-4213-4fab-b841-7e5bbf66088e");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");

fn stacked_triggers(game: &Game) -> usize {
    game.state
        .rules
        .stack
        .iter()
        .filter(|entry| matches!(entry.kind, StackKind::Triggered { .. }))
        .count()
}

fn observe_opponent(game: &Game) -> Observation {
    match game.observe(PlayerId(1), Budget::unlimited()) {
        QueryResult::Complete(QueryValue::Observation(view)) => view,
        _ => panic!("opponent observation unavailable"),
    }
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
        Driver::pass(&mut game);
        Driver::pass(&mut game);
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(
            game.zone(Driver::object(&game, 2)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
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

#[test]
fn cast_predicates_use_the_same_public_appearance_for_either_morph() {
    let observations = [
        ("Thelonite Hermit", true),
        ("Ainok Survivalist", true),
        ("Ainok Survivalist", false),
    ]
    .map(|(morph, face_down)| {
        let mut game = Game::new(prepare(
            board(
                &[SKY_SCOURER, SENTINEL, HERMIT, AINOK],
                TurnStep::PrecombatMain,
            )
            .permanent_or_hand("Sky Scourer", 0, 0, false)
            .permanent_or_hand("Kozilek's Sentinel", 0, 0, false)
            .permanent_or_hand(morph, 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false),
        ));
        if face_down {
            let card = Driver::object(&game, 2);
            Driver::action(&mut game, Action::CastFaceDown { card });
            Driver::pay(&mut game, &[3, 4, 5]);
            let choice = Driver::request(&mut game, 1);
            assert_eq!(choice.reason, Reason::OrderTriggers);
            assert_eq!(choice.candidates.len(), 2);
            assert_recoverable((&game).into());
            Driver::answer(&mut game, 1, Answer::Order { order: vec![0, 1] });
        } else {
            Driver::cast(&mut game, CardId(2));
            Driver::pay(&mut game, &[3, 4]);
        }
        assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
        assert_eq!(stacked_triggers(&game), if face_down { 2 } else { 0 });
        assert_recoverable((&game).into());
        observe_opponent(&game)
    });
    assert_eq!(observations[0], observations[1]);
}

#[test]
fn cast_predicates_match_devoid_and_ignore_a_spell_copy() {
    let mut definitions = compiled(&[PROWLER, DISCIPLE, SKY_SCOURER, SENTINEL, TWINCAST], true);
    // As in the entry-X witness, widen Twincast's checked target for this
    // test. CR 707.10: copying a permanent spell does not cast the copy.
    definitions[4].spell.as_mut().unwrap().targets[0].domain =
        mtg_contracts::TargetDomain::stack_spells();
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Stormkeld Prowler", 0, 0, false)
        .permanent_or_hand("Serra Disciple", 0, 0, false)
        .permanent_or_hand("Sky Scourer", 0, 0, false)
        .permanent_or_hand("Gilded Lotus", 0, 0, true)
        .permanent_or_hand("Twincast", 0, 0, true)
        .permanent_or_hand("Kozilek's Sentinel", 0, 0, true);
    for _ in 0..8 {
        setup = setup.permanent_or_hand("Island", 0, 0, false);
    }
    let mut game = Game::new(prepare(setup.permanent_or_hand("Mountain", 0, 0, false)));
    Driver::cast(&mut game, CardId(5));
    Driver::pay(&mut game, &[6, 14]);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    // CR 702.114a: Sentinel is colorless even though its cost contains {R}.
    assert_eq!(stacked_triggers(&game), 1);
    assert_recoverable((&game).into());
    settle(&mut game);

    Driver::cast(&mut game, CardId(3));
    Driver::pay(&mut game, &[7, 8, 9, 10, 11]);
    let order = Driver::request(&mut game, 1);
    assert_eq!(order.reason, Reason::OrderTriggers);
    assert_eq!(order.candidates.len(), 4);
    Driver::answer(
        &mut game,
        1,
        Answer::Order {
            order: vec![0, 1, 2, 3],
        },
    );
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    let original = game.state.rules.stack[0].id;
    Driver::cast(&mut game, CardId(4));
    let decision = Driver::request(&mut game, 1);
    let answer = decision
        .pick_one(&Candidate::Stack { stack: original })
        .unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut game, &[12, 13]);
    Driver::pass(&mut game);
    Driver::pass(&mut game);
    assert_eq!(Driver::request(&mut game, 1).reason, Reason::Priority);
    assert_eq!(stacked_triggers(&game), 4);
    assert_eq!(game.state.rules.stack.len(), 6);
    let copy = game.state.rules.stack.last().unwrap();
    assert_ne!(copy.id, original);
    assert!(matches!(copy.kind, StackKind::Spell));
    assert_recoverable((&game).into());
}
