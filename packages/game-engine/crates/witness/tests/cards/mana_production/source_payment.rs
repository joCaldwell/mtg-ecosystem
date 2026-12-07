//! CR 118.3, 602.5, 605.3, 608.2h and 733.1.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;

const BLOOM: &str = record!("7c699180-d18e-4599-acd1-27b951d82136");
const ARRAY: &str = record!("91303465-4b98-4ecc-82f4-cfd2f9a0f8a7");
const REPOSITORY: &str = record!("cbbc530f-e51b-423e-b219-23bb580fd834");
const SHRINE: &str = record!("6047a38c-ec03-428d-9f4f-15d767f8176e");
const MIND_STONE: &str = record!("c97361b5-af16-4a7b-af85-a429dbaf4ad2");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");

fn charge_count(game: &Game, object: ObjectId) -> Quantity {
    game.current(object)
        .unwrap()
        .counter_count(&CounterKind::Named {
            name: "charge".into(),
        })
}

fn source_offer(game: &mut Game, object: ObjectId) -> bool {
    let offer = Driver::request(game, Q);
    offer
        .index(&Candidate::Action {
            action: Action::ActivateMana { object },
        })
        .is_some()
}

fn resolve_stack(game: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(game, Q);
        assert_eq!(d.reason, Reason::Priority);
        if game.state.rules.stack.is_empty() {
            return;
        }
        Driver::pass(game);
    }
    panic!("stack did not resolve");
}

#[test]
fn mana_bloom_pays_a_counter_once_per_turn() {
    let mut setup = board(BLOOM, "Mana Bloom");
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut game = Game::new(setup.libraries("Forest", 12).prepare());
    Driver::cast(&mut game, CardId(0));
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::AnnounceX);
    Driver::answer(&mut game, Q, Answer::Number { value: 2.into() });
    Driver::pay(&mut game, &[1, 2, 3]);
    resolve_stack(&mut game);

    let bloom = Driver::object(&game, 0);
    assert_eq!(charge_count(&game, bloom), 2.into());
    activate_mana(&mut game, Q, 0);
    assert_recoverable_pending(&game);
    pick_color(&mut game, Q, Color::W);
    assert!(!source_offer(&mut game, bloom));
    assert_eq!(mana(&game, Color::W), 1.into());
    assert_eq!(charge_count(&game, bloom), 1.into());
    assert!(!game.current(bloom).unwrap().tapped);
    assert_recoverable((&game).into());

    let current = game.turn().number;
    advance_round(&mut game, current);
    assert!(source_offer(&mut game, bloom));
    activate_mana(&mut game, Q, 0);
    pick_color(&mut game, Q, Color::U);
    assert!(!source_offer(&mut game, bloom));
    assert_eq!(charge_count(&game, bloom), 0.into());
    assert_eq!(mana(&game, Color::U), 1.into());
    assert_recoverable((&game).into());
}

#[test]
fn gemstone_array_can_pay_its_last_counter_on_the_same_turn() {
    let mut setup = board_with(&[ARRAY, REPOSITORY])
        .permanent_or_hand("Gemstone Array", 0, 0, false)
        .permanent_or_hand("Colossal Dreadmaw", 0, 0, true);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Forest", 0, 0, false);
    }
    let mut game = Game::new(setup.libraries("Forest", 12).prepare());
    let array = Driver::object(&game, 0);
    assert!(!source_offer(&mut game, array));
    for payment in [[2, 3], [4, 5]] {
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: array,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut game, &payment);
        resolve_stack(&mut game);
    }
    Driver::cast(&mut game, CardId(1));
    for remaining in [1, 0] {
        activate_mana(&mut game, Q, 0);
        pick_color(&mut game, Q, Color::G);
        assert_eq!(charge_count(&game, array), remaining.into());
    }
    assert!(!source_offer(&mut game, array));
    assert_recoverable((&game).into());
    Driver::pay(&mut game, &[]);
    assert!(source_offer(&mut game, array));
    assert_eq!(mana(&game, Color::G), 0.into());
    assert_eq!(charge_count(&game, array), 2.into());
    assert_recoverable((&game).into());
}

#[test]
fn shrine_counts_its_committed_departure_during_payment() {
    for (count, spell, payable) in [
        (0, "Mind Stone", false),
        (2, "Mind Stone", true),
        (2, "Colossal Dreadmaw", false),
    ] {
        for exile in [false, true] {
            let mut setup = board_with(&[SHRINE, MIND_STONE, REST_IN_PEACE])
                .permanent_or_hand("Shrine of Boundless Growth", 0, 0, false)
                .permanent_or_hand(spell, 0, 0, true);
            if exile {
                setup = setup.permanent_or_hand("Rest in Peace", 1, 1, false);
            }
            let forest_start = 2 + u32::from(exile);
            for _ in 0..count {
                setup = setup.permanent_or_hand("Forest", 0, 0, false);
            }
            for _ in 0..count {
                setup = setup.permanent_or_hand("Llanowar Elves", 0, 0, true);
            }
            let mut game = Game::new(setup.libraries("Forest", 12).prepare());
            let shrine = Driver::object(&game, 0);
            for n in 0..count {
                Driver::cast(&mut game, CardId(forest_start + count + n));
                Driver::pay(&mut game, &[forest_start + n]);
                resolve_stack(&mut game);
            }
            assert_eq!(charge_count(&game, shrine), i64::from(count).into());
            Driver::cast(&mut game, CardId(1));
            activate_mana(&mut game, Q, 0);
            assert!(matches!(
                Driver::request(&mut game, Q).reason,
                Reason::Mana { source: None }
            ));
            assert!(game.current(shrine).is_err());
            let successor = Driver::object(&game, 0);
            assert_eq!(
                game.zone(successor),
                Some(if exile {
                    Zone::Exile
                } else {
                    Zone::Graveyard { owner: P0 }
                }),
            );
            assert_eq!(charge_count(&game, successor), 0.into());
            assert_eq!(mana(&game, Color::C), i64::from(count).into());
            assert_recoverable((&game).into());

            Driver::pay(&mut game, &[]);
            resolve_stack(&mut game);
            if !payable {
                assert_eq!(Driver::object(&game, 0), shrine);
                assert!(!game.current(shrine).unwrap().tapped);
                assert_eq!(charge_count(&game, shrine), i64::from(count).into());
                assert_eq!(
                    game.zone(Driver::object(&game, 1)),
                    Some(Zone::Hand { owner: P0 })
                );
            } else {
                assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Battlefield));
                assert_eq!(Driver::object(&game, 0), successor);
            }
            assert_recoverable((&game).into());
        }
    }
}
