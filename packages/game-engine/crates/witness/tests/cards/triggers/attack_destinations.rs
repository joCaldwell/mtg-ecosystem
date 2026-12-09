//! CR 508.3a–e and 508.5: a declaration commits creature, destination and
//! defending seat, with different multiplicities for different triggers.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

const JACE: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
const BAIRD: &str = record!("69aa6809-5468-413a-94c9-562e6de93957");
const CRUSHER: &str = record!("597bce51-af89-4d13-9a97-667b4f4f4694");
const RESCUE: &str = record!("f0ae687a-7222-4521-a514-ba10373fed7e");
const DISTURBANCE: &str = record!("6cbd36d9-de47-41b0-9ef4-a72ca01adccd");
const PREDATION: &str = record!("69ea4ce2-f749-4d5b-a392-efcfdce14a30");
const TOWER: &str = record!("1861e642-21d5-4232-89f3-b5557f2946c1");
const CATHEDRAL: &str = record!("5ff647e4-730a-498f-8f2c-5bd64d5a9780");
const SHARPSHOOTER: &str = record!("40d6e1ff-995b-42fc-8146-8d5e5f1adcd9");
const LICH: &str = record!("7264d3b3-fd46-4ea3-a85d-f0b068c331ad");

fn declare(g: &mut Game, attacks: &[(ObjectId, Candidate<Rules>)]) {
    let d = (0..16)
        .find_map(|_| {
            let decision = Driver::request(g, u64::MAX);
            if decision.reason == Reason::Attackers {
                return Some(decision);
            }
            assert_eq!(decision.reason, Reason::Priority);
            Driver::pass(g);
            None
        })
        .expect("the attack decision");
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected an attacker pick");
    };
    let picks = slots
        .iter()
        .map(|slot| {
            attacks
                .iter()
                .find(|(attacker, _)| {
                    slot.subject == d.index(&Candidate::Object { object: *attacker })
                })
                .map_or_else(Vec::new, |(_, target)| vec![d.index(target).unwrap()])
        })
        .collect();
    g.respond(d.player, d.id, Answer::Pick { picks }).unwrap();
}

fn put_triggers_on_stack(g: &mut Game) {
    drive(g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
}

fn triggers_from(g: &Game, source: ObjectId) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|item| {
            item.source == Some(source) && matches!(item.kind, StackKind::Triggered { .. })
        })
        .count()
}

fn add_bears(board: Board, count: usize) -> Board {
    (0..count).fold(board, |board, _| {
        board.card("Grizzly Bears", 0, 0, Zone::Battlefield)
    })
}

/// CR 508.1b, 508.5: attacking another opponent marks the attacked seat.
/// An attack on the Lich's controller or on an opponent's planeswalker
/// does not satisfy its printed player test.
#[test]
fn calculating_lich_reads_only_the_directly_attacked_opponent() {
    let board = board(&[LICH, JACE], TurnStep::BeginningCombat)
        .card("Calculating Lich", 1, 1, Zone::Battlefield)
        .card("Jace Beleren", 2, 2, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(add_bears(board, 3)), TraceMode::Detailed);
    let [lich, jace, first, second, third] = [0, 1, 2, 3, 4].map(|id| Driver::object(&g, id));
    let before = [0, 1, 2].map(|seat| life(&g, seat));
    declare(
        &mut g,
        &[
            (
                first,
                Candidate::Player {
                    player: PlayerId(2),
                },
            ),
            (
                second,
                Candidate::Player {
                    player: PlayerId(1),
                },
            ),
            (third, Candidate::Object { object: jace }),
        ],
    );
    put_triggers_on_stack(&mut g);
    assert_eq!(triggers_from(&g, lich), 1);
    assert_recoverable_pending(&g);
    settle(&mut g);
    assert_eq!(life(&g, 0), before[0]);
    assert_eq!(life(&g, 1), before[1]);
    assert_eq!(life(&g, 2), plus(&before[2], -1));
    assert_recoverable((&g).into());
}

#[test]
fn curses_distinguish_attacking_the_enchanted_player_from_their_planeswalker() {
    let board = board(&[DISTURBANCE, PREDATION, JACE], TurnStep::PrecombatMain)
        .permanent_or_hand("Curse of Disturbance", 0, 0, true)
        .permanent_or_hand("Curse of Predation", 0, 0, true)
        .card("Jace Beleren", 1, 1, Zone::Battlefield)
        .card("Swamp", 0, 0, Zone::Battlefield)
        .card("Forest", 0, 0, Zone::Battlefield);
    let board = (0..4).fold(board, |board, _| {
        board.card("Plains", 0, 0, Zone::Battlefield)
    });
    let mut g = Game::with_trace(prepare(add_bears(board, 3)), TraceMode::Detailed);
    for (aura, lands) in [(0, [3, 5, 6]), (1, [4, 7, 8])] {
        Driver::cast(&mut g, CardId(aura));
        let target = Driver::request(&mut g, u64::MAX);
        let enchanted = target
            .pick_one(&Candidate::Player {
                player: PlayerId(1),
            })
            .unwrap();
        g.respond(target.player, target.id, enchanted).unwrap();
        Driver::pay(&mut g, &lands);
        settle(&mut g);
    }
    let [disturbance, predation, jace] = [0, 1, 2].map(|card| Driver::object(&g, card));
    let bears = [9, 10, 11].map(|card| Driver::object(&g, card));
    let player = Candidate::Player {
        player: PlayerId(1),
    };
    declare(
        &mut g,
        &[
            (bears[0], player.clone()),
            (bears[1], player),
            (bears[2], Candidate::Object { object: jace }),
        ],
    );
    put_triggers_on_stack(&mut g);
    assert_eq!(triggers_from(&g, disturbance), 1);
    assert_eq!(triggers_from(&g, predation), 2);
    assert_recoverable_pending(&g);
    settle(&mut g);

    let zombies: Vec<_> = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| g.state.rules.tokens.contains_key(&o.id.card))
        .map(|o| o.controller)
        .collect();
    // The attacker is the Curse's controller, who creates the first token.
    // Its instruction for each attacking opponent has no further recipient.
    assert_eq!(zombies, [PlayerId(0)]);
    assert_eq!(
        bears.map(|bear| g.current(bear).unwrap().plus_one_counters.clone()),
        [1.into(), 1.into(), 0.into()]
    );
    assert_recoverable((&g).into());
}

#[test]
fn annihilator_keeps_the_defending_seat_after_the_planeswalker_leaves() {
    let board = board(&[CRUSHER, JACE, RESCUE], TurnStep::BeginningCombat)
        .card("Ulamog's Crusher", 0, 0, Zone::Battlefield)
        .card("Jace Beleren", 1, 1, Zone::Battlefield)
        .permanent_or_hand("Rescue", 1, 1, true)
        .card("Island", 1, 1, Zone::Battlefield)
        .card("Plains", 1, 1, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
    let [crusher, jace] = [0, 1].map(|card| Driver::object(&g, card));
    declare(&mut g, &[(crusher, Candidate::Object { object: jace })]);
    put_triggers_on_stack(&mut g);
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(2));
    let target = Driver::request(&mut g, u64::MAX);
    g.respond(target.player, target.id, target.targets(vec![jace]))
        .unwrap();
    Driver::pay(&mut g, &[3]);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && g.current(jace).is_err()
    });
    assert_eq!(triggers_from(&g, crusher), 1);
    assert_recoverable_pending(&g);

    let decision = (0..16)
        .find_map(|_| {
            let decision = Driver::request(&mut g, u64::MAX);
            if decision.reason == Reason::Sacrifice {
                return Some(decision);
            }
            assert_eq!(decision.reason, Reason::Priority);
            Driver::pass(&mut g);
            None
        })
        .expect("annihilator asks the defending player to sacrifice");
    assert_eq!(decision.player, PlayerId(1));
    let lands = [3, 4].map(|card| Driver::object(&g, card));
    assert_eq!(decision.objects_offered(), lands);
    assert_recoverable_pending(&g);
    let picks = vec![
        lands
            .iter()
            .map(|object| {
                decision
                    .index(&Candidate::Object { object: *object })
                    .unwrap()
            })
            .collect(),
    ];
    g.respond(decision.player, decision.id, Answer::Pick { picks })
        .unwrap();
    settle(&mut g);
    assert!(lands.into_iter().all(|land| g.current(land).is_err()));
    assert_recoverable((&g).into());
}

/// CR 508.1k, 506.5 and 702.149a: a creature sacrificed to pay for the
/// attack is no longer a companion for exalted or training.
#[test]
fn alone_and_greater_power_use_the_same_actual_attacker_rows() {
    let board = board(
        &[BAIRD, CATHEDRAL, SHARPSHOOTER, TOWER],
        TurnStep::BeginningCombat,
    )
    .card("Apprentice Sharpshooter", 0, 0, Zone::Battlefield)
    .card("Grizzly Bears", 0, 0, Zone::Battlefield)
    .card("Cathedral of War", 0, 0, Zone::Battlefield)
    .card("Phyrexian Tower", 0, 0, Zone::Battlefield)
    .card("Baird, Steward of Argive", 1, 1, Zone::Battlefield);
    let mut g = Game::with_trace(prepare(board), TraceMode::Detailed);
    let [sharpshooter, bear, cathedral, tower] = [0, 1, 2, 3].map(|card| Driver::object(&g, card));
    let defender = Candidate::Player {
        player: PlayerId(1),
    };
    declare(
        &mut g,
        &[(sharpshooter, defender.clone()), (bear, defender)],
    );
    let payment = Driver::request(&mut g, u64::MAX);
    let source = payment
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: tower },
        })
        .unwrap();
    g.respond(
        payment.player,
        payment.id,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    )
    .unwrap();
    let ability = Driver::request(&mut g, u64::MAX);
    let sacrifice = ability
        .pick_one(&Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
        })
        .unwrap();
    g.respond(ability.player, ability.id, sacrifice).unwrap();
    Driver::pick_object(&mut g, bear);
    Driver::pay(&mut g, &[]);
    put_triggers_on_stack(&mut g);
    assert_eq!(g.state.rules.combat.len(), 1);
    assert_eq!(g.state.rules.combat[0].attacker, sharpshooter);
    assert_eq!(triggers_from(&g, cathedral), 1);
    assert_eq!(triggers_from(&g, sharpshooter), 0);
    assert_recoverable_pending(&g);
    settle(&mut g);
    assert_eq!(
        g.characteristics(sharpshooter).unwrap().power,
        Some(2.into())
    );
    assert_eq!(
        g.current(sharpshooter).unwrap().plus_one_counters,
        Quantity::zero()
    );
    assert_recoverable((&g).into());
}
