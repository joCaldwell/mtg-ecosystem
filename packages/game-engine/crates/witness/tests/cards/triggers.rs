//! Track 3A wave W7: trigger events as pure-KIR event patterns, from exact
//! current-cut source on private boards. Each witness checks state validity
//! and an exact snapshot round trip; the ones driven only by accepted
//! inputs also replay from their journal.
//! Pinned CR 507.1, 508.3a, 603.2, 603.3b, 603.4, 603.6a, 603.10a, 700.4,
//! 704.5m: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{EventPattern, Tiers, definition_tiers};
use mtg_core::HistoryFact;
use mtg_core::testkit::*;
use mtg_witness::record;

mod annihilator_mentor;
mod attack_destinations;
mod cast_predicates;
mod combat_keywords;
mod delayed_event_objects;
mod departed_objects;
mod discard_events;
mod event_alternatives;
mod event_gates;
mod grouped_damage_source;
mod intervening_history;
mod keyword_triggers;
mod land_plays;
mod object_roles;
mod observed_events;
mod pending_death_watches;
mod resolution_triggers;
mod simultaneous_occurrences;
mod source_counter_reads;
mod turn_history;
mod upkeep_keywords;
mod vocabulary;

const UTVARA_HELLKITE: &str = record!("05a6a571-643e-429e-8e5c-1c3f8b0dc746");
const UNDEAD_AUGUR: &str = record!("c26887e1-27f4-4550-921b-53460e43c079");
const HOWLING_MINE: &str = record!("d26b27db-a567-4631-b4b6-7294222fbdd1");
const ELEMENTAL_BOND: &str = record!("d9a7e5a6-3e41-4fc6-987a-18fe1b9d67dd");
const SHATTERED_ANGEL: &str = record!("e339c6cb-c75d-4dd4-8c1a-78f844983242");
const IMPACT_TREMORS: &str = record!("9242cd3e-1a71-4700-8182-9c1005616033");
const ICHOR_WELLSPRING: &str = record!("5b5ef43b-13fd-4461-8d2d-18be65e9a790");

/// The frozen `cards`, each `Executes` only when `executes_only`.
fn compiled(cards: &[&str], executes_only: bool) -> Vec<Definition> {
    cards
        .iter()
        .map(|raw| {
            let def = mtg_witness::lower(raw);
            let tiers = definition_tiers(&def).unwrap();
            assert!(!executes_only || tiers == Tiers::EXECUTES);
            def
        })
        .collect()
}

/// Answer every decision with the default (pass, no attack unless listed,
/// no blocks, triggers in offered order) until `stop` holds, checking state
/// at each trigger-ordering decision.
fn drive(g: &mut Game, attack: &[ObjectId], stop: impl Fn(&Game) -> bool) {
    for _ in 0..256 {
        let d = g.req();
        if stop(g) {
            return;
        }
        let answer = match &d.reason {
            Reason::Priority | Reason::Blockers => default_answer(&d),
            Reason::Attackers => d.attack(attack.iter().map(|a| (*a, PlayerId(1))).collect()),
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            Reason::OrderTriggers => {
                assert_restorable(g);
                Answer::Order {
                    order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
                }
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.reply(&d, answer);
    }
    panic!("the board never reached its stop");
}

/// A triggered ability is on top of the stack.
fn triggered(g: &Game) -> bool {
    g.state
        .rules
        .stack
        .last()
        .is_some_and(|s| matches!(s.kind, StackKind::Triggered { .. }))
}

fn settle(g: &mut Game) {
    drive(g, &[], |g| {
        g.state.rules.stack.is_empty()
            && g.state.rules.pending_triggers.is_empty()
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_restorable(g);
}

/// The intervening checks recorded for `source`, in order, as passed flags.
fn intervening(g: &Game, source: ObjectId) -> Vec<(bool, bool)> {
    g.trace()
        .diagnostics()
        .filter_map(|e| match e {
            Event::TriggerConditionChecked {
                source: s,
                stage,
                check,
                ..
            } if *s == source => Some((
                matches!(stage, InterveningStage::Match { .. }),
                check.passed,
            )),
            _ => None,
        })
        .collect()
}

/// Howling Mine: "At the beginning of each player's draw step, if this
/// artifact is untapped, that player draws an additional card." Two Mines
/// under different controllers trigger at the active player's draw step;
/// CR 603.3b puts the active player's trigger on the stack first, so the
/// nonactive player's resolves first. Both draws go to the active player.
#[test]
fn howling_mines_trigger_in_apnap_order_for_the_active_player() {
    let prepared = mtg_witness::board_executes(&[HOWLING_MINE])
        .step(TurnStep::Upkeep)
        .battlefield(0, "Howling Mine")
        .battlefield(1, "Howling Mine")
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let mines = [g.obj(0), g.obj(1)];
    assert!(matches!(
        g.definition(CardId(0)).unwrap().triggered[0]
            .condition
            .pattern(),
        EventPattern::StepBegins { .. }
    ));
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 2);
    assert_eq!(g.state.rules.turn.step, TurnStep::Draw);
    let controllers: Vec<_> = g.state.rules.stack.iter().map(|s| s.controller).collect();
    assert_eq!(controllers, [PlayerId(0), PlayerId(1)]);
    assert_eq!(
        g.state
            .rules
            .stack
            .iter()
            .map(|s| s.source.unwrap())
            .collect::<Vec<_>>(),
        mines
    );
    assert_restorable(&g);
    assert_eq!(g.hand_cards(0).len(), 1, "the draw step's own draw");
    settle(&mut g);
    assert_eq!((g.hand_cards(0).len(), g.hand_cards(1).len()), (3, 0));
    for mine in mines {
        assert_eq!(intervening(&g, mine), [(true, true), (false, true)]);
    }
    assert_recoverable((&g).into());
}

/// Activate Icy Manipulator ("{1}, {T}: Tap target artifact, creature, or
/// land.") on `target`, paying with `land`.
fn icy(g: &mut Game, icy: ObjectId, target: ObjectId, land: u32) {
    let activate = g.next_test_decision().select(Candidate::Action {
        action: Action::ActivateAbility {
            object: icy,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    });
    Driver::answer(g, u64::MAX, activate);
    let targets = g.next_test_decision().targets(vec![target]);
    Driver::answer(g, u64::MAX, targets);
    Driver::pay(g, &[land]);
}

/// CR 603.4: the Mine's "if this artifact is untapped" is checked when the
/// draw step begins and again as the ability resolves. Tapped by Icy
/// Manipulator during the upkeep, it does not trigger; tapped in response
/// to its trigger, it does nothing.
#[test]
fn howling_mine_rechecks_its_intervening_if_on_resolution() {
    for tap_before in [true, false] {
        let prepared = mtg_witness::board_executes(&[HOWLING_MINE])
            .step(TurnStep::Upkeep)
            .battlefield(0, "Howling Mine")
            .battlefield(0, "Icy Manipulator")
            .battlefield(0, "Plains")
            .libraries("Island", 6)
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let (mine, manipulator) = (g.obj(0), g.obj(1));
        g.req();
        if tap_before {
            icy(&mut g, manipulator, mine, 2);
            settle(&mut g);
            assert!(g.current(mine).unwrap().tapped);
        }
        drive(&mut g, &[], |g| {
            g.state.rules.turn.step == TurnStep::Draw
                && matches!(g.state.rules.frame, Frame::Priority)
        });
        if tap_before {
            assert!(g.state.rules.stack.is_empty());
            assert_eq!(intervening(&g, mine), [(true, false)]);
        } else {
            assert_eq!(g.state.rules.stack.len(), 1);
            assert_restorable(&g);
            icy(&mut g, manipulator, mine, 2);
            settle(&mut g);
            assert_eq!(intervening(&g, mine), [(true, true), (false, false)]);
        }
        assert_eq!(g.hand_cards(0).len(), 1, "only the draw step's own draw");
        assert_recoverable((&g).into());
    }
}

/// Elemental Bond: "Whenever a creature you control with power 3 or
/// greater enters, draw a card." The pattern reads the entering creature on
/// the battlefield and retains those facts as `Entered` evidence; a 2/2 or
/// an opponent's 6/6 does not trigger it.
#[test]
fn elemental_bond_reads_the_entering_creature_on_the_battlefield() {
    let board = mtg_witness::board_executes(&[ELEMENTAL_BOND])
        .battlefield(0, "Elemental Bond")
        .hand(0, "Grizzly Bears")
        .hand(0, "Colossal Dreadmaw")
        .hand(1, "Colossal Dreadmaw")
        .battlefield_n(0, "Forest", 8);
    let mut g = board.libraries("Island", 6).game(TraceMode::Detailed);
    let before = g.hand_cards(0).len();
    g.play_spell(1).pay(&[4, 5]).to_priority();
    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), before - 1, "a 2/2 draws nothing");
    g.play_spell(2).pay(&[6, 7, 8, 9, 10, 11]).to_priority();
    drive(&mut g, &[], triggered);
    let [entry] = g.state.rules.stack.as_slice() else {
        panic!("one entry trigger");
    };
    let StackKind::Triggered { witness, .. } = &entry.kind else {
        panic!("{entry:?}");
    };
    let dreadmaw = g.object_id(CardId(2)).unwrap();
    assert!(
        matches!(witness, TriggerEventWitness::Entered { entrant, .. }
        if entrant.object == dreadmaw && entrant.characteristics.power == Some(6.into()))
    );
    assert_restorable(&g);
    settle(&mut g);
    assert_eq!(
        g.hand_cards(0).len(),
        before - 1,
        "the Dreadmaw left the hand, its trigger drew"
    );
    assert_recoverable((&g).into());
    // CR 109.5: an opponent's 6/6 is not a creature "you control".
    let entry = ProposedEvent::Move {
        object: g.obj(3),
        destination: Zone::Battlefield,
    };
    g.commit(entry, BatchCause::Fixture).unwrap();
    assert!(g.state.rules.pending_triggers.is_empty());
    g.validate_state().unwrap();
}

/// Undead Augur: "Whenever this creature or another Zombie you control
/// dies, you draw a card and lose 1 life." Infest kills two Augurs and a
/// Bears together; each Augur looks back at the battlefield before the
/// deaths (CR 603.10a) and sees itself and the other: four abilities
/// trigger, none for the Bears.
#[test]
fn undead_augurs_dying_together_see_each_other() {
    let prepared = mtg_witness::board_executes(&[UNDEAD_AUGUR])
        .battlefield_n(0, "Undead Augur", 2)
        .battlefield(0, "Grizzly Bears")
        .hand(0, "Infest")
        .battlefield_n(0, "Swamp", 2)
        .battlefield(0, "Swamp")
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    g.play_spell(3).pay(&[4, 5, 6]).to_priority();
    drive(&mut g, &[], |g| g.state.rules.pending_triggers.len() == 4);
    assert_restorable(&g);
    let start = g.life(0);
    let before = g.hand_cards(0).len();
    settle(&mut g);
    assert_eq!(
        (g.hand_cards(0).len(), g.life(0)),
        (before + 4, plus(&start, -4))
    );
    assert_recoverable((&g).into());
}

/// Utvara Hellkite: "Whenever a Dragon you control attacks, create a 6/6
/// red Dragon creature token with flying." Each declared Dragon is matched
/// as it attacks (CR 508.3a); a Bears attacking beside it is not.
#[test]
fn utvara_hellkite_triggers_once_per_attacking_dragon() {
    let prepared = mtg_witness::board_executes(&[UTVARA_HELLKITE])
        .step(TurnStep::BeginningCombat)
        .battlefield(0, "Utvara Hellkite")
        .battlefield(0, "Grizzly Bears")
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let attackers = [g.obj(0), g.obj(1)];
    drive(&mut g, &attackers, |g| !g.state.rules.stack.is_empty());
    assert_eq!(g.state.rules.stack.len(), 1);
    assert_restorable(&g);
    let tokens = g.state.rules.tokens.len();
    settle(&mut g);
    assert_eq!(g.state.rules.tokens.len(), tokens + 1);
    assert_recoverable((&g).into());
}

/// Shattered Angel: "Whenever a land an opponent controls enters, you may
/// gain 3 life." The entering land's controller concedes with the trigger
/// on the stack. The frozen entry facts are those of the event, when that
/// player was in the game (CR 800.4a), so state validation, restore and
/// replay keep the trigger, and it resolves for its surviving controller.
#[test]
fn shattered_angel_keeps_its_trigger_when_the_lands_controller_concedes() {
    let prepared = mtg_witness::board_executes(&[SHATTERED_ANGEL])
        .step(TurnStep::PostcombatMain)
        .battlefield(0, "Shattered Angel")
        .hand(1, "Forest")
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let forest = g.obj(1);
    let start = g.life(0);
    drive(&mut g, &[], |g| {
        g.state.rules.turn_owner == PlayerId(1)
            && g.state.rules.turn.step == TurnStep::PrecombatMain
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    Driver::action(&mut g, Action::PlayLand { object: forest });
    drive(&mut g, &[], triggered);
    assert!(matches!(
        &g.state.rules.stack[0].kind,
        StackKind::Triggered {
            witness: TriggerEventWitness::Entered { .. },
            ..
        }
    ));
    assert_restorable(&g);
    g.concede(PlayerId(1)).unwrap();
    assert_restorable(&g);
    // The departed player is still a seat of this game; a seat that never
    // existed is not.
    let mut forged = g.fork();
    let StackKind::Triggered {
        witness: TriggerEventWitness::Entered { entrant, .. },
        ..
    } = &mut forged.state.rules.stack[0].kind
    else {
        panic!("expected an entry witness");
    };
    entrant.controller = PlayerId(255);
    assert!(forged.validate_state().is_err());
    settle(&mut g);
    assert_eq!(g.life(0), plus(&start, 3));
    assert_recoverable((&g).into());
}

/// CR 603.2c, 603.6a, 603.10a: entry and death use the same printed
/// ability, each on the source's own incarnation.
#[test]
fn lane_d_wellspring_uses_one_ability_for_entry_and_death() {
    let prepared = mtg_witness::board_executes(&[ICHOR_WELLSPRING])
        .hand(0, "Ichor Wellspring")
        .hand(0, "Shatter")
        .battlefield_n(0, "Island", 3)
        .battlefield(0, "Mountain")
        .libraries("Island", 6)
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let definition = g.definition(CardId(0)).unwrap();
    let [ability] = definition.triggered.as_slice() else {
        panic!("one printed trigger");
    };
    assert!(matches!(
        ability.condition.pattern(),
        EventPattern::AnyOf { .. }
    ));

    g.play_spell(0).pay(&[2, 3]).to_priority();
    drive(&mut g, &[], triggered);
    let source = g.obj(0);
    assert_eq!(g.state.rules.stack.len(), 1);
    assert!(matches!(
        &g.state.rules.stack[0].kind,
        StackKind::Triggered {
            ability: EffectiveTriggerAbility::Intrinsic { index: 0 },
            witness: TriggerEventWitness::ZoneChange { change: movement, .. },
            ..
        } if movement.successor == source && movement.destination == Zone::Battlefield
    ));
    assert_restorable(&g);
    assert_eq!(g.hand_cards(0).len(), 1);

    // The death and entry triggers for this incarnation can coexist.
    g.play_spell(1)
        .target_obj(source)
        .pay(&[4, 5])
        .to_priority();
    drive(&mut g, &[], |g| {
        triggered(g) && g.state.rules.stack.len() == 2
    });
    let StackKind::Triggered {
        ability: EffectiveTriggerAbility::Intrinsic { index: 0 },
        witness: TriggerEventWitness::ZoneChange {
            change: movement, ..
        },
        ..
    } = &g.state.rules.stack[1].kind
    else {
        panic!("same printed trigger on death");
    };
    assert_eq!(movement.previous, source);
    assert_eq!(movement.destination, Zone::Graveyard { owner: PlayerId(0) });
    assert_restorable(&g);
    let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    let StackKind::Triggered { witness, .. } = &mut forged.state.rules.stack[1].kind else {
        unreachable!()
    };
    *witness = TriggerEventWitness::Tapped {
        object: source,
        controller: PlayerId(0),
    };
    assert_forgery_rejected(&g, forged, "invalid triggered event binding");

    let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
    let StackKind::Triggered {
        witness: TriggerEventWitness::ZoneChange { member, .. },
        ..
    } = &mut forged.state.rules.stack[1].kind
    else {
        unreachable!()
    };
    member.occurrence.path.push(0);
    assert_forgery_rejected(&g, forged, "triggered invocation invariant");

    for (slot, different_path, error) in [
        (1, false, "duplicate trigger occurrence"),
        (1, true, "duplicate trigger movement"),
        (0, true, "duplicate trigger movement"),
    ] {
        let mut forged: Snapshot = strict_read(&g.snapshot().unwrap()).unwrap();
        let mut duplicate = forged.state.rules.stack[slot].clone();
        let StackKind::Triggered {
            trigger_id,
            event: TriggerOccurrenceId::Batch(occurrence),
            witness: TriggerEventWitness::ZoneChange { member, .. },
            ..
        } = &mut duplicate.kind
        else {
            unreachable!()
        };
        trigger_id.0 = forged.state.rules.next_trigger_id;
        duplicate.id.0 = forged.state.rules.next_stack_id;
        forged.state.rules.next_trigger_id += 1;
        forged.state.rules.next_stack_id += 1;
        if different_path {
            occurrence.path.push(0);
            member.occurrence = occurrence.clone();
        }
        forged.state.rules.stack.push(duplicate);
        assert_forgery_rejected(&g, forged, error);
    }

    settle(&mut g);
    assert_eq!(g.hand_cards(0).len(), 2);
    assert_recoverable((&g).into());
}

fn assert_forgery_rejected(g: &Game, mut forged: Snapshot, expected: &str) {
    forged.state_sha256 = digest(&forged.state).unwrap();
    let error = Game::read_snapshot(g.prepared.as_ref().clone(), &canonical(&forged).unwrap())
        .err()
        .expect("forged snapshot rejected");
    assert!(error.contains(expected), "{error}");
}
