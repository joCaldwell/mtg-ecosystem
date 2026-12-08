//! A printed "while" on a trigger event (CR 603.2): the ability triggers
//! only if the condition holds as the event occurs, and the condition is
//! never checked again. An intervening "if" is checked at both times
//! (CR 603.4). The gate reads the state just after its event (CR 603.10),
//! the state an intervening "if" on that event reads first.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const RAVENING_WARG: &str = record!("8060d231-7477-441d-b249-8e75aa1d7791");
const HEIR_OF_THE_WILDS: &str = record!("35cb88aa-6ed9-4a2d-9bbc-5937e1df4f4a");
const BURNING_SUN_CAVALRY: &str = record!("9da7e8b5-887d-4174-b7aa-982fd052fcd1");
const PUGNACIOUS_HAMMERSKULL: &str = record!("da989677-3647-46b8-aa56-b2cfb60f7a2a");

const SKYBOX_FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");

/// Drive to the declare-attackers step's first priority with `attackers`
/// declared.
fn declared(g: &mut Game, attackers: &[ObjectId]) {
    drive(g, attackers, |g| {
        g.state.rules.turn.step == TurnStep::DeclareAttackers
            && matches!(g.state.rules.frame, Frame::Priority)
    });
}

fn power(g: &Game, object: ObjectId) -> Option<Quantity> {
    g.characteristics(object).unwrap().power
}

/// Ravening Warg: "Whenever this creature attacks while you control a
/// creature with power 4 or greater, you gain 2 life." The gate is read as
/// the attack is declared and never again: one match check, none at
/// resolution. An uncrewed Vehicle is not a creature (CR 301.7b).
#[test]
fn ravening_warg_reads_its_gate_as_it_attacks() {
    for (support, fires) in [
        (Some("Colossal Dreadmaw"), true),
        (None, false),
        (Some("Skybox Ferry"), false),
    ] {
        let mut definitions = compiled(&[RAVENING_WARG], true);
        definitions.extend(compiled(&[SKYBOX_FERRY], false));
        let mut setup = board_with(definitions, TurnStep::BeginningCombat).permanent_or_hand(
            "Ravening Warg",
            0,
            0,
            false,
        );
        if let Some(name) = support {
            setup = setup.permanent_or_hand(name, 0, 0, false);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let warg = Driver::object(&g, 0);
        let before = life(&g, 0);
        declared(&mut g, &[warg]);
        assert_eq!(triggered(&g), fires, "{support:?}");
        assert_eq!(intervening(&g, warg), [(true, fires)], "{support:?}");
        settle(&mut g);
        assert_eq!(life(&g, 0), plus(&before, if fires { 2 } else { 0 }));
        assert_eq!(intervening(&g, warg), [(true, fires)], "no second read");
        assert_recoverable((&g).into());
    }
}

/// Ravening Warg and Heir of the Wilds ("Whenever this creature attacks, if
/// you control a creature with power 4 or greater, this creature gets
/// +1/+1 until end of turn.") attack beside Colossal Dreadmaw, which is
/// murdered in response. The Warg's gate was part of its event (CR 603.2),
/// so it still resolves; the Heir's intervening "if" is checked again and
/// fails (CR 603.4). Both restore from their recorded evidence with the
/// condition now false, and forged evidence is refused.
#[test]
fn a_gate_is_not_checked_again_but_an_intervening_if_is() {
    let setup = board(
        &[RAVENING_WARG, HEIR_OF_THE_WILDS],
        TurnStep::BeginningCombat,
    )
    .permanent_or_hand("Ravening Warg", 0, 0, false)
    .permanent_or_hand("Heir of the Wilds", 0, 0, false)
    .permanent_or_hand("Colossal Dreadmaw", 0, 0, false)
    .permanent_or_hand("Murder", 0, 0, true)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false)
    .permanent_or_hand("Swamp", 0, 0, false);
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let [warg, heir, dreadmaw] = [0, 1, 2].map(|i| Driver::object(&g, i));
    let before = life(&g, 0);
    // `drive` checks the pending triggers at their ordering decision.
    declared(&mut g, &[warg, heir]);
    assert_eq!(g.state.rules.stack.len(), 2);
    Driver::cast(&mut g, CardId(3));
    Driver::pick_object(&mut g, dreadmaw);
    Driver::pay(&mut g, &[4, 5, 6]);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 2 && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_ne!(
        g.current(dreadmaw).ok().map(|o| o.zone),
        Some(Zone::Battlefield)
    );
    assert_recoverable((&g).into());
    for (passed, cleared) in [(false, false), (true, true)] {
        let mut forged = g.fork();
        let check = forged
            .state
            .rules
            .stack
            .iter_mut()
            .find_map(|entry| match &mut entry.kind {
                StackKind::Triggered {
                    match_condition: Some(check),
                    ..
                } if entry.source == Some(warg) => Some(check),
                _ => None,
            })
            .expect("the Warg's match evidence");
        check.passed = passed;
        if cleared {
            check.observed.clear();
        }
        let error = forged.validate_state().unwrap_err();
        assert!(
            error.contains("invalid trigger match condition proof"),
            "{error}"
        );
    }
    settle(&mut g);
    assert_eq!(life(&g, 0), plus(&before, 2));
    assert_eq!(power(&g, heir), Some(2.into()));
    assert_eq!(intervening(&g, warg), [(true, true)]);
    assert_eq!(intervening(&g, heir), [(true, true), (false, false)]);
    assert_recoverable((&g).into());
}

/// Burning Sun Cavalry: "Whenever this creature attacks or blocks while you
/// control a Dinosaur, this creature gets +1/+1 until end of turn." One gate
/// over both branches (CR 603.2c), read here as it blocks (CR 509.3a).
#[test]
fn burning_sun_cavalry_reads_its_gate_as_it_blocks() {
    for (dinosaur, fires) in [(true, true), (false, false)] {
        let mut setup = board(
            &[BURNING_SUN_CAVALRY, PUGNACIOUS_HAMMERSKULL],
            TurnStep::BeginningCombat,
        )
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Burning Sun Cavalry", 1, 1, false);
        if dinosaur {
            setup = setup.permanent_or_hand("Pugnacious Hammerskull", 1, 1, false);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let (bears, cavalry) = (Driver::object(&g, 0), Driver::object(&g, 1));
        let mut placed = false;
        for _ in 0..64 {
            if g.state.rules.turn.step == TurnStep::DeclareBlockers
                && matches!(g.state.rules.frame, Frame::Priority)
            {
                placed = true;
                break;
            }
            let d = Driver::request(&mut g, u64::MAX);
            let answer = match &d.reason {
                Reason::Attackers => d.attack(vec![(bears, PlayerId(1))]),
                Reason::Blockers => d.block(vec![(cavalry, bears)]),
                Reason::Priority => mtg_witness::temporary::pass(&d),
                other => panic!("unexpected decision {other:?}"),
            };
            g.respond(d.player, d.id, answer).unwrap();
        }
        assert!(placed);
        assert_eq!(triggered(&g), fires);
        assert_eq!(intervening(&g, cavalry), [(true, fires)]);
        checked(&g);
        drive(&mut g, &[], |g| {
            g.state.rules.stack.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
        });
        let expected = if fires { 3 } else { 2 };
        assert_eq!(power(&g, cavalry), Some(expected.into()));
        assert_recoverable((&g).into());
    }
}

const EMBERWILDE_CAPTAIN: &str = record!("4f4ec0fa-fcaf-4dc2-9c67-ee7881f5f77d");
const THRONE_OF_THE_HIGH_CITY: &str = record!("9684447a-5955-4bc7-8ad0-8bb8b316873b");
const THORN: &str = record!("a7894a81-8c0a-4015-8bc1-2698cf5306d1");
const HEROES: &str = record!("9f2f12cc-0adb-482d-bbce-05e4ce8850c4");
const AUTOMATON: &str = record!("d50b1d2e-1825-432a-ab73-068fdc356f50");

/// Like `drive`, but each seat declares its own listed attackers on its own
/// turn, at the listed defender.
fn drive_attacks(g: &mut Game, attacks: &[(ObjectId, u8)], stop: impl Fn(&Game) -> bool) {
    for _ in 0..1024 {
        let d = Driver::request(g, u64::MAX);
        if stop(g) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(
                attacks
                    .iter()
                    .filter(|(attacker, _)| {
                        g.current(*attacker)
                            .is_ok_and(|o| o.controller == d.player && o.zone == Zone::Battlefield)
                    })
                    .map(|(attacker, seat)| (*attacker, PlayerId(*seat)))
                    .collect(),
            ),
            Reason::Blockers => d.block(vec![]),
            Reason::OrderTriggers => {
                checked(g);
                Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                }
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the board never reached its stop");
}

/// `seat` has priority in its own `step`.
fn at(seat: u8, step: TurnStep) -> impl Fn(&Game) -> bool {
    move |g| {
        g.state.rules.active == Some(PlayerId(seat))
            && g.state.rules.turn.step == step
            && matches!(g.state.rules.frame, Frame::Priority)
    }
}

/// The active player has priority with an ability on the stack in its
/// declare-attackers step.
fn attack_triggered(g: &Game) -> bool {
    g.state.rules.turn.step == TurnStep::DeclareAttackers
        && matches!(g.state.rules.frame, Frame::Priority)
        && triggered(g)
}

/// `seat` takes priority, then activates `object`'s one printed nonmana
/// ability with `target` and pays with `lands`.
fn activate(g: &mut Game, seat: u8, object: ObjectId, target: Option<u8>, lands: &[u32]) {
    for _ in 0..8 {
        let d = Driver::request(g, u64::MAX);
        assert_eq!(d.reason, Reason::Priority);
        if d.player == PlayerId(seat) {
            break;
        }
        Driver::pass(g);
    }
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    if let Some(player) = target {
        let d = Driver::request(g, u64::MAX);
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        let answer = d.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(player),
        }]);
        g.respond(d.player, d.id, answer).unwrap();
    }
    if lands.is_empty() && !matches!(Driver::request(g, u64::MAX).reason, Reason::Mana { .. }) {
        return;
    }
    Driver::pay(g, lands);
}

/// Refuse the `source`'s match evidence on the stack once it is forged.
fn forged_match_refused(g: &Game, source: ObjectId) {
    for (passed, cleared) in [(false, false), (true, true)] {
        let mut forged = g.fork();
        let check = forged
            .state
            .rules
            .stack
            .iter_mut()
            .find_map(|entry| match &mut entry.kind {
                StackKind::Triggered {
                    match_condition: Some(check),
                    ..
                } if entry.source == Some(source) => Some(check),
                _ => None,
            })
            .expect("the gate's match evidence");
        check.passed = passed;
        if cleared {
            check.observed.clear();
        }
        let error = forged.validate_state().unwrap_err();
        assert!(
            error.contains("invalid trigger match condition proof"),
            "{error}"
        );
    }
}

/// CR 603.2: Throne of the High City ("{4}, {T}, Sacrifice this land: You
/// become the monarch.") makes seat 1 the monarch in response to the
/// Captain's trigger. The trigger still resolves, since the gate is never
/// read again, and it restores with the gate now false.
#[test]
fn emberwilde_captain_resolves_after_the_monarch_changes_in_response() {
    let mut definitions = compiled(&[EMBERWILDE_CAPTAIN], true);
    definitions.extend(compiled(&[THRONE_OF_THE_HIGH_CITY, THORN], false));
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Emberwilde Captain", 0, 0, false)
        .permanent_or_hand("Thorn of the Black Rose", 0, 0, true);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Swamp", 0, 0, false);
    }
    setup = setup
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .permanent_or_hand("Throne of the High City", 1, 1, false);
    for _ in 0..4 {
        setup = setup.permanent_or_hand("Mountain", 1, 1, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    let [captain, bears, throne] = [0, 6, 7].map(|id| Driver::object(&g, id));
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2, 3, 4, 5]);
    settle(&mut g);
    assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
    drive_attacks(&mut g, &[(bears, 0)], attack_triggered);
    assert_eq!(intervening(&g, captain), [(true, true)]);
    activate(&mut g, 1, throne, None, &[8, 9, 10, 11]);
    drive_attacks(&mut g, &[], |g| {
        g.state.rules.monarch == Some(PlayerId(1)) && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert!(triggered(&g));
    checked(&g);
    assert_recoverable_pending(&g);
    forged_match_refused(&g, captain);
    let hand = hand(&g, 1);
    settle(&mut g);
    assert_eq!(life(&g, 1), plus(&40.into(), -i64::try_from(hand).unwrap()));
    assert_eq!(intervening(&g, captain), [(true, true)], "no second read");
    assert_recoverable((&g).into());
}

/// Reader test, not a card witness: Heroes in a Half Shell's grouped
/// combat-damage trigger ("Whenever one or more Mutants, Ninjas, and/or
/// Turtles you control deal combat damage to a player, …") given the gate
/// "while you're the monarch". Heroes hits seat 1 and a Universal Automaton
/// (changeling) hits seat 2: one damage batch, a group for each player hit
/// (CR 603.2c). The gate is read once per group, as each group is matched
/// (CR 510.3a, 603.10), and never at resolution.
#[test]
fn a_grouped_damage_gate_is_read_once_per_group() {
    for monarch in [true, false] {
        let mut heroes = compiled(&[HEROES], false).remove(0);
        let mtg_contracts::TriggerCondition::Event { match_if, .. } =
            &mut heroes.triggered[0].condition;
        *match_if = Some(mtg_contracts::kir::Cond::Designated {
            players: mtg_contracts::kir::PlayerExpr::you(mtg_contracts::kir::Context::Triggered),
            designation: mtg_contracts::kir::PlayerDesignation::Monarch,
        });
        heroes.capabilities = heroes.requirements();
        let mut definitions = vec![heroes];
        definitions.extend(compiled(&[AUTOMATON, THORN], false));
        let mut setup = board_with(definitions, TurnStep::PrecombatMain)
            .permanent_or_hand("Heroes in a Half Shell", 0, 0, false)
            .permanent_or_hand("Universal Automaton", 0, 0, false)
            .permanent_or_hand("Thorn of the Black Rose", 0, 0, true);
        for _ in 0..4 {
            setup = setup.permanent_or_hand("Swamp", 0, 0, false);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let [heroes, automaton] = [0, 1].map(|id| Driver::object(&g, id));
        if monarch {
            Driver::cast(&mut g, CardId(2));
            Driver::pay(&mut g, &[3, 4, 5, 6]);
            settle(&mut g);
            assert_eq!(g.state.rules.monarch, Some(PlayerId(0)));
        }
        let before = hand(&g, 0);
        let attacks = [(heroes, 1), (automaton, 2)];
        drive_attacks(&mut g, &attacks, at(0, TurnStep::CombatDamage));
        let groups = intervening(&g, heroes);
        assert_eq!(groups, [(true, monarch); 2], "a read per group");
        assert_eq!(g.state.rules.stack.len(), 2 * usize::from(monarch));
        checked(&g);
        if monarch {
            assert_recoverable_pending(&g);
        }
        settle(&mut g);
        assert_eq!(intervening(&g, heroes), groups, "no read at resolution");
        assert_eq!(hand(&g, 0), before + 2 * usize::from(monarch));
        assert_recoverable((&g).into());
    }
}
