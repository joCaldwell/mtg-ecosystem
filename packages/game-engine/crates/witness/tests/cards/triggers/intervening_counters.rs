//! CR 122.1–2, 603.4, 603.10a, 608.2h: an intervening condition reads
//! counters on its source or on the event's last battlefield appearance.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;

const QUEST: &str = record!("7f65178e-dd2e-44aa-a68f-f8694e0b250a");
const DUSKMAGE: &str = record!("44958014-7e30-4e70-9aef-b148843f9c45");
const MIND_ROT: &str = record!("ad44cf74-b717-48fb-9fa2-77512024d76a");
const BASTION: &str = record!("9fb8cd81-403a-4988-8f1c-b8eccf8abd9c");
const VISION_SKEINS: &str = record!("6d42dff5-97ec-4768-b112-84a3584d0b87");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const RIVER_HERALDS_BOON: &str = record!("682eb224-cab4-4829-810b-72e63a9ceb5d");
const CREMATE: &str = record!("c6a2e410-b182-48d1-aeb2-bc8de27e9cd2");
const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

fn reads(g: &Game, source: ObjectId) -> Vec<Vec<Observed>> {
    g.trace()
        .diagnostics()
        .filter_map(|event| match event {
            Event::TriggerConditionChecked {
                source: id, check, ..
            } if *id == source => Some(check.observed.clone()),
            _ => None,
        })
        .collect()
}

fn observed<const N: usize>(values: [i64; N]) -> Vec<Observed> {
    values
        .into_iter()
        .map(|value| Observed::Value(value.into()))
        .collect()
}

fn quest_balance(g: &Game, quest: ObjectId) -> Quantity {
    g.current(quest)
        .unwrap()
        .counter_count(&CounterKind::Named {
            name: "quest".into(),
        })
}

fn quest_board(accept: i64) -> Game {
    let mut definitions = compiled(&[QUEST], true);
    definitions.extend(compiled(
        &[MIND_ROT, BASTION, VISION_SKEINS, DISENCHANT],
        false,
    ));
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .seats(4)
        .permanent_or_hand("Quest for the Nihil Stone", 0, 0, false)
        .permanent_or_hand("Mind Rot", 0, 0, true)
        .permanent_or_hand("Karn's Bastion", 0, 0, false)
        .permanent_or_hand("Disenchant", 0, 0, true)
        .permanent_or_hand("Vision Skeins", 0, 0, true)
        .permanent_or_hand("Island", 1, 1, true)
        .permanent_or_hand("Island", 1, 1, true)
        .permanent_or_hand("Island", 2, 2, true);
    for land in [
        "Swamp", "Swamp", "Swamp", "Plains", "Plains", "Island", "Island", "Island", "Island",
        "Island",
    ] {
        setup = setup.permanent_or_hand(land, 0, 0, false);
    }
    // A, B, C and D each have six Islands in their library.
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    assert_eq!(g.active_player(), Some(A));
    assert_eq!(g.turn().step, TurnStep::PrecombatMain);
    let quest = Driver::object(&g, 0);
    assert!(
        !g.characteristics(quest)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    Driver::cast(&mut g, CardId(1));
    let target = Driver::request(&mut g, u64::MAX);
    g.respond(target.player, target.id, target.player_targets(vec![B]))
        .unwrap();
    Driver::pay(&mut g, &[8, 9, 10]);
    drive(&mut g, &[], |g| {
        g.next_test_decision().reason == Reason::ResolveDiscard
    });
    let discard = Driver::request(&mut g, u64::MAX);
    assert_eq!(discard.player, B);
    assert_eq!(discard.candidates.len(), 2);
    g.respond(
        discard.player,
        discard.id,
        Answer::Pick {
            picks: vec![vec![0, 1]],
        },
    )
    .unwrap();
    for index in 0..2 {
        drive(&mut g, &[], |g| {
            g.next_test_decision().reason == Reason::OptionalEffect
        });
        let offer = Driver::request(&mut g, u64::MAX);
        assert_eq!(offer.player, A);
        let flag = if index < accept {
            Flag::Accept
        } else {
            Flag::Decline
        };
        g.respond(
            offer.player,
            offer.id,
            offer.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
    }
    settle(&mut g);
    assert_eq!(hand(&g, 1), 0);
    assert_eq!(quest_balance(&g, quest), accept.into());
    g
}

fn upkeep(g: &mut Game, turn: u64, seat: u8) {
    drive(g, &[], |g| {
        g.turn().number == turn && g.turn().step == TurnStep::Upkeep
    });
    assert_eq!(g.active_player(), Some(PlayerId(seat)));
}

#[test]
fn quest_reads_the_active_opponents_hand_and_its_own_counters() {
    for count in [1, 2] {
        let mut g = quest_board(count);
        let quest = Driver::object(&g, 0);
        let first_turn = g.turn().number;
        upkeep(&mut g, first_turn + 1, 1);
        assert_eq!(intervening(&g, quest), [(true, count == 2)]);
        assert_eq!(reads(&g, quest), [observed([0, count])]);
        assert_eq!(triggered(&g), count == 2);
        assert_recoverable((&g).into());
        settle(&mut g);
        assert_eq!(life(&g, 1), (if count == 2 { 35 } else { 40 }).into());

        upkeep(&mut g, first_turn + 2, 2);
        assert_eq!((hand(&g, 2), hand(&g, 3)), (1, 0));
        assert!(!triggered(&g));
        assert_eq!(intervening(&g, quest).last(), Some(&(true, false)));
        assert_eq!(reads(&g, quest).last(), Some(&observed([1, count])));
        assert_eq!(life(&g, 2), 40.into());

        upkeep(&mut g, first_turn + 3, 3);
        assert_eq!(hand(&g, 3), 0);
        assert_eq!(intervening(&g, quest).last(), Some(&(true, count == 2)));
        assert_eq!(triggered(&g), count == 2);
        settle(&mut g);
        assert_eq!(life(&g, 3), (if count == 2 { 35 } else { 40 }).into());
        assert_eq!(life(&g, 0), 40.into());
        assert_eq!(life(&g, 2), 40.into());
        assert_recoverable((&g).into());
    }
}

fn upkeep_priority_to_a(g: &mut Game) {
    for seat in [B, PlayerId(2), PlayerId(3)] {
        assert_eq!(Driver::request(g, u64::MAX).player, seat);
        Driver::pass(g);
    }
    assert_eq!(Driver::request(g, u64::MAX).player, A);
}

#[test]
fn quest_rechecks_counters_and_hand_after_responses() {
    let mut g = quest_board(2);
    let quest = Driver::object(&g, 0);
    let first_turn = g.turn().number;
    upkeep(&mut g, first_turn + 1, 1);
    assert_eq!(intervening(&g, quest), [(true, true)]);
    assert_eq!(reads(&g, quest), [observed([0, 2])]);
    assert_recoverable((&g).into());
    upkeep_priority_to_a(&mut g);
    let bastion = Driver::object(&g, 2);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: bastion,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[13, 14, 15, 16]);
    crate::proliferate(&mut g, 0, &[(quest, true)], None);
    drive(&mut g, &[], triggered);
    assert_eq!(quest_balance(&g, quest), 3.into());

    for response in [None, Some(3), Some(4)] {
        let mut branch = g.fork();
        if let Some(card) = response {
            upkeep_priority_to_a(&mut branch);
            Driver::cast(&mut branch, CardId(card));
            if card == 3 {
                Driver::pick_object(&mut branch, quest);
                Driver::pay(&mut branch, &[11, 12]);
            } else {
                Driver::pay(&mut branch, &[11, 17]);
            }
            drive(&mut branch, &[], triggered);
        }
        let departed = response == Some(3);
        let refilled = response == Some(4);
        if departed {
            let successor = Driver::object(&branch, 0);
            assert_ne!(successor, quest);
            assert_eq!(branch.zone(successor), Some(Zone::Graveyard { owner: A }));
            assert_eq!(quest_balance(&branch, successor), 0.into());
        }
        assert_eq!(hand(&branch, 1), if refilled { 2 } else { 0 });
        assert_recoverable((&branch).into());
        settle(&mut branch);
        assert_eq!(
            intervening(&branch, quest),
            [(true, true), (false, !refilled)]
        );
        assert_eq!(
            reads(&branch, quest),
            [
                observed([0, 2]),
                observed([if refilled { 2 } else { 0 }, 3])
            ]
        );
        assert_eq!(life(&branch, 1), (if refilled { 40 } else { 35 }).into());
        for seat in [0, 2, 3] {
            assert_eq!(life(&branch, seat), 40.into());
        }
        assert_recoverable((&branch).into());
    }
}

#[test]
fn promising_duskmage_reads_its_departure_counter_after_restore() {
    for boosted in [false, true] {
        let mut definitions = compiled(&[DUSKMAGE], true);
        definitions.extend(compiled(&[RIVER_HERALDS_BOON, CREMATE], false));
        // A, B, C and D each have six Islands in their library.
        let mut g = Game::with_trace(
            prepare(
                board_with(definitions, TurnStep::PrecombatMain)
                    .seats(4)
                    .permanent_or_hand("Promising Duskmage", 0, 0, false)
                    .permanent_or_hand("Murder", 0, 0, true)
                    .permanent_or_hand("River Heralds' Boon", 0, 0, true)
                    .permanent_or_hand("Cremate", 0, 0, true)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Forest", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false)
                    .permanent_or_hand("Swamp", 0, 0, false),
            ),
            TraceMode::Detailed,
        );
        let mage = Driver::object(&g, 0);
        if boosted {
            Driver::cast(&mut g, CardId(2));
            let d = Driver::request(&mut g, u64::MAX);
            let Answer::Pick { mut picks } = d.targets(vec![mage]) else {
                panic!("expected targets for River Heralds' Boon");
            };
            picks.push(vec![]);
            g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
            Driver::pay(&mut g, &[4, 5]);
            settle(&mut g);
        }
        let counter = i64::from(boosted);
        assert_eq!(g.current(mage).unwrap().plus_one_counters, counter.into());
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, mage);
        Driver::pay(&mut g, &[6, 7, 8]);
        drive(&mut g, &[], |g| g.zone(mage).is_none());
        let successor = Driver::object(&g, 0);
        assert_ne!(successor, mage);
        assert_eq!(g.zone(successor), Some(Zone::Graveyard { owner: A }));
        assert_eq!(g.current(successor).unwrap().plus_one_counters, 0.into());
        assert_eq!(reads(&g, mage), [observed([counter])]);
        assert_eq!(intervening(&g, mage), [(true, boosted)]);
        assert_eq!(triggered(&g), boosted);
        assert_recoverable((&g).into());
        if boosted {
            Driver::cast(&mut g, CardId(3));
            Driver::pick_object(&mut g, successor);
            Driver::pay(&mut g, &[9]);
            drive(&mut g, &[], triggered);
            assert_eq!(g.zone(Driver::object(&g, 0)), Some(Zone::Exile));
            assert_recoverable((&g).into());
        }
        let before = hand(&g, 0);
        settle(&mut g);
        assert_eq!(hand(&g, 0), before + usize::from(boosted));
        if boosted {
            assert_eq!(intervening(&g, mage), [(true, true), (false, true)]);
            assert_eq!(reads(&g, mage), [observed([1]), observed([1])]);
        } else {
            assert_eq!(intervening(&g, mage), [(true, false)]);
        }
        assert_recoverable((&g).into());
    }
}
