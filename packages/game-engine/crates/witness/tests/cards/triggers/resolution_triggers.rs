//! current-cut delayed and reflexive trigger witnesses.
//! CR 400.7j, 513.2, 603.3b, 603.7, 603.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const LIBERATE: &str = record!("f17e6c85-4813-4b0f-a0e9-d295822e9bb5");
const CASEY_JONES: &str = record!("bc163b5a-0b1a-4257-8c07-5c7d5284015f");
const SPARKTONGUE_DRAGON: &str = record!("1817acd5-5ed0-47b8-8e56-4715a488867e");
const RUTHLESS_LAWBRINGER: &str = record!("82b6a283-9897-4ce1-8de3-e7579cc9b75b");
const SAVAI_THUNDERMANE: &str = record!("620a2037-8bf5-48e0-af94-f4f7d3650c60");
const BELOVED_BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const FLOURISHING_FOX: &str = record!("44add927-4e6b-408e-907f-6a665add8b16");

pub(super) fn deliveries(g: &Game) -> usize {
    g.trace()
        .diagnostics()
        .filter(|e| {
            matches!(
                e,
                Event::TriggerCollected {
                    ability: EffectiveTriggerAbility::Followup { .. },
                    ..
                }
            )
        })
        .count()
}

/// CR 110.2a, 603.7c: Liberate targets a creature you control and returns
/// that card under its owner's control.
#[test]
fn liberate_returns_a_creature_you_control_to_its_owner() {
    let mut g = Game::new(prepare(
        board(&[LIBERATE], TurnStep::PrecombatMain)
            .permanent_or_hand("Liberate", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    ));
    Driver::cast(&mut g, CardId(0));
    let choice = Driver::request(&mut g, u64::MAX);
    assert!(matches!(choice.reason, Reason::Targets { .. }));
    for id in [2, 3] {
        assert!(
            choice
                .pick_one(&Candidate::Object {
                    object: Driver::object(&g, id),
                })
                .is_err()
        );
    }
    let target = Driver::object(&g, 1);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[4, 5]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    assert_recoverable((&g).into());
    drive(&mut g, &[], triggered);
    assert_eq!(g.state.rules.turn.step, TurnStep::End);
    settle(&mut g);
    let returned = g.current(Driver::object(&g, 1)).unwrap();
    assert_eq!(returned.zone, Zone::Battlefield);
    assert_eq!(returned.controller, PlayerId(1));
    checked(&g);
}

#[test]
fn resolution_created_your_next_upkeep_skips_the_other_players_upkeep() {
    let mut setup = board(&[CASEY_JONES], TurnStep::PrecombatMain)
        .seed([41; 32])
        .permanent_or_hand("Casey Jones, Vigilante", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, true);
    for _ in 0..8 {
        setup = setup.permanent_or_hand("Mountain", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    mtg_witness::equipped::cast(&mut g, u64::MAX, 0, vec![]);
    assert_eq!(hand(&g, 0), 4);
    drive(&mut g, &[], |g| {
        g.state.rules.turn.number == 2 && g.state.rules.turn.step == TurnStep::Upkeep
    });
    assert_eq!(deliveries(&g), 0);
    drive(&mut g, &[], triggered);
    assert_eq!(
        (g.state.rules.turn.number, g.state.rules.turn.step),
        (5, TurnStep::Upkeep)
    );
    checked(&g);
    settle(&mut g);
    assert_eq!(hand(&g, 0), 1);
    assert_recoverable((&g).into());
}

#[test]
fn resolution_created_reflexive_targets_after_the_payment() {
    let mut game = Game::new(prepare(
        board(&[SPARKTONGUE_DRAGON], TurnStep::PrecombatMain)
            .permanent_or_hand("Sparktongue Dragon", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false),
    ));
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3, 4, 5]);
    let payment = vocabulary::until_reason(&mut game, Reason::OptionalEffect);
    assert_eq!(payment.player, PlayerId(0));
    assert!(game.top().unwrap().entity_targets.is_empty());
    let answer = payment
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    game.respond(payment.player, payment.id, answer).unwrap();
    Driver::pay(&mut game, &[6, 7, 8]);
    let target = Driver::request(&mut game, 1);
    assert!(target.candidates.contains(&Candidate::Player {
        player: PlayerId(1)
    }));
    assert_recoverable((&game).into());
    let answer = target.entity_targets(vec![TargetEntity::Player {
        player: PlayerId(1),
    }]);
    game.respond(target.player, target.id, answer).unwrap();
    settle(&mut game);
    assert_eq!(game.state.rules.players[1].life, 37.into());
}

/// Ruthless Lawbringer: "When this creature enters, you may sacrifice
/// another creature. When you do, destroy target nonland permanent." Cards:
/// 0 the Lawbringer in hand, 1-3 its lands and 4 an opponent's Sol Ring.
/// With `soul`, Beloved Beggar (5) is first cast from the graveyard with
/// disturb {4}{W}{W} (6-11), so Generous Soul is on the battlefield: "If
/// Generous Soul would be put into a graveyard from anywhere, exile it
/// instead."
fn lawbringer(soul: bool) -> Game {
    let mut setup = board(
        &[RUTHLESS_LAWBRINGER, BELOVED_BEGGAR],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Ruthless Lawbringer", 0, 0, true)
    .permanent_or_hand("Plains", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Sol Ring", 1, 1, false);
    if soul {
        setup = setup.card(
            "Beloved Beggar",
            0,
            0,
            Zone::Graveyard { owner: PlayerId(0) },
        );
        for _ in 0..6 {
            setup = setup.permanent_or_hand("Plains", 0, 0, false);
        }
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    if soul {
        let card = Driver::object(&g, 5);
        Driver::action(&mut g, Action::CastBackFace { card });
        Driver::pay(&mut g, &[6, 7, 8, 9, 10, 11]);
        settle(&mut g);
        let soul = g.current(Driver::object(&g, 5)).unwrap();
        assert_eq!(
            (soul.zone, soul.id.face),
            (Zone::Battlefield, CardFace::Back)
        );
    }
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    g
}

/// The Lawbringer's resolution payment (CR 118.12), offering only the
/// Generous Soul: "another creature" never offers the Lawbringer itself.
fn lawbringer_payment() -> (Game, Decision<Rules>) {
    let mut g = lawbringer(true);
    let payment = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    assert_eq!(payment.player, PlayerId(0));
    assert_eq!(
        payment.candidates,
        vec![
            Candidate::Flag {
                flag: Flag::Decline
            },
            Candidate::Object {
                object: Driver::object(&g, 5)
            },
        ]
    );
    checked(&g);
    assert_recoverable((&g).into());
    (g, payment)
}

/// Sacrifice the Generous Soul; its own replacement exiles it instead of
/// putting it into the graveyard. It was still sacrificed (CR 701.21a), and
/// the payment was made (CR 118.12), so the reflexive trigger is created and
/// its target chosen as it is put on the stack (CR 603.12, 603.3d). Returns
/// the game at that target choice.
fn lawbringer_paid() -> (Game, Decision<Rules>) {
    let (mut g, payment) = lawbringer_payment();
    let soul = Driver::object(&g, 5);
    g.respond(payment.player, payment.id, payment.pick_object(soul))
        .unwrap();
    let target = Driver::request(&mut g, u64::MAX);
    assert!(
        matches!(target.reason, Reason::Targets { .. }),
        "{target:?}"
    );
    let exiled = g.current(Driver::object(&g, 5)).unwrap();
    assert_eq!(
        (exiled.zone, exiled.id.face),
        (Zone::Exile, CardFace::Front)
    );
    assert_eq!(deliveries(&g), 1);
    checked(&g);
    assert_recoverable((&g).into());
    (g, target)
}

#[test]
fn when_you_do_follows_a_sacrifice_replaced_into_exile() {
    let (mut g, target) = lawbringer_paid();
    let lawbringer = g
        .state
        .rules
        .objects
        .values()
        .find(|o| o.id.card == CardId(0))
        .unwrap()
        .id;
    let sol_ring = Driver::object(&g, 4);
    assert!(
        target
            .candidates
            .contains(&Candidate::Object { object: sol_ring })
    );
    g.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Object { object: sol_ring }]),
    )
    .unwrap();
    // The trigger is its own stack object, and a player gets priority
    // before it resolves (CR 603.3, 117.3b).
    let priority = Driver::request(&mut g, u64::MAX);
    assert_eq!(priority.reason, Reason::Priority);
    let top = g.top().unwrap();
    assert!(matches!(top.kind, StackKind::Triggered { .. }));
    assert_eq!(top.source, Some(lawbringer));
    assert_recoverable((&g).into());
    settle(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 4)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(deliveries(&g), 1);
    assert_recoverable((&g).into());
}

/// Savai Thundermane: "Whenever you cycle a card, you may pay {2}. When you
/// do, this creature deals 2 damage to target creature and you gain 2
/// life." Both instructions of the reflexive body run, and "this creature"
/// is the trigger's source (CR 603.7e). Flourishing Fox ("Cycling {1}") is
/// the cycled card.
#[test]
fn when_you_do_runs_a_two_step_body_from_its_source() {
    let mut setup = board(
        &[SAVAI_THUNDERMANE, FLOURISHING_FOX],
        TurnStep::PrecombatMain,
    )
    .permanent_or_hand("Savai Thundermane", 0, 0, false)
    .permanent_or_hand("Flourishing Fox", 0, 0, true)
    .permanent_or_hand("Grizzly Bears", 1, 1, false);
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Plains", 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let (savai, fox, bears) = (
        Driver::object(&g, 0),
        Driver::object(&g, 1),
        Driver::object(&g, 2),
    );
    let before = life(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: fox,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[3]);
    let payment = vocabulary::until_reason(&mut g, Reason::OptionalEffect);
    let answer = payment
        .pick_one(&Candidate::Flag { flag: Flag::Accept })
        .unwrap();
    g.respond(payment.player, payment.id, answer).unwrap();
    Driver::pay(&mut g, &[4, 5]);
    let target = Driver::request(&mut g, u64::MAX);
    assert!(
        target
            .candidates
            .contains(&Candidate::Object { object: bears })
    );
    assert_recoverable((&g).into());
    g.respond(
        target.player,
        target.id,
        target.entity_targets(vec![TargetEntity::Object { object: bears }]),
    )
    .unwrap();
    assert_eq!(g.top().unwrap().source, Some(savai));
    settle(&mut g);
    assert_eq!(
        g.current(Driver::object(&g, 2)).unwrap().zone,
        Zone::Graveyard { owner: PlayerId(1) }
    );
    assert_eq!(life(&g, 0), plus(&before, 2));
    assert_recoverable((&g).into());
}
