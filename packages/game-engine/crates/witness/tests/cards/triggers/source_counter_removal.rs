//! A triggered ability removes counters from its own source (CR 113.7):
//! from the source as it is when the instruction is performed, only while
//! it is the same object on the battlefield (CR 400.7), as many as are
//! there (CR 609.3). A -1/-1 counter's removal changes power and toughness
//! at once (CR 613.4c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::CounterKind;

const ENCUMBERED_REEJEREY: &str = record!("7668f7bc-9a43-4024-87c3-995aa0a65aaa");
const RELUCTANT_DOUNGUARD: &str = record!("162dcfa0-36e4-41cd-8322-08e810ff04d4");
const BRISTLEBANE_BATTLER: &str = record!("592689f2-f17c-40d6-b880-431f4b6a6b0c");
const RAISE_THE_ALARM: &str = record!("5b2364d7-a811-4595-a1b4-224c70555ffa");
const RESTORATION_ANGEL: &str = record!("dfbd3afc-9905-4cff-a4f4-df08a4d0a7fa");

const MINUS: CounterKind = CounterKind::MinusOneMinusOne;

fn minus(g: &Game, object: ObjectId) -> Quantity {
    g.current(object).unwrap().counter_count(&MINUS)
}

fn pt(g: &Game, object: ObjectId) -> (Quantity, Quantity) {
    let row = g.characteristics(object).unwrap();
    (row.power.unwrap(), row.toughness.unwrap())
}

fn sized(power: i64, toughness: i64) -> (Quantity, Quantity) {
    (power.into(), toughness.into())
}

fn cast(g: &mut Game, card: u32, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pay(g, lands);
}

/// Each card lowers whole (Bristlebane Battler's ward is its other triggered
/// ability), with one triggered ability that removes one -1/-1 counter from
/// its source.
#[test]
fn source_removals_lower_whole() {
    const REMOVAL: &str = r#"{"amount":"1","counter":{"counter":"minus_one_minus_one"},"from":{"ref":"source"},"verb":"remove_counters"}"#;
    for definition in compiled(
        &[
            ENCUMBERED_REEJEREY,
            RELUCTANT_DOUNGUARD,
            BRISTLEBANE_BATTLER,
        ],
        true,
    ) {
        let removals = definition
            .triggered
            .iter()
            .filter(|ability| {
                serde_json::to_value(ability)
                    .unwrap()
                    .to_string()
                    .contains(REMOVAL)
            })
            .count();
        assert_eq!(removals, 1, "{}", definition.name);
    }
}

/// Encumbered Reejerey: "This creature enters with three -1/-1 counters on
/// it. Whenever this creature becomes tapped while it has a -1/-1 counter on
/// it, remove a -1/-1 counter from it." Icy Manipulator taps it; the trigger
/// takes one counter off and it is 3/2 as the trigger resolves.
#[test]
fn reejerey_loses_a_counter_when_it_becomes_tapped() {
    let prepared = prepare(
        board(&[ENCUMBERED_REEJEREY], TurnStep::PrecombatMain)
            .permanent_or_hand("Encumbered Reejerey", 0, 0, true)
            .permanent_or_hand("Icy Manipulator", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false),
    );
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    cast(&mut g, 0, &[2, 3]);
    settle(&mut g);
    let reejerey = Driver::object(&g, 0);
    let manipulator = Driver::object(&g, 1);
    assert_eq!(minus(&g, reejerey), 3.into());
    assert_eq!(pt(&g, reejerey), sized(2, 1));
    icy(&mut g, manipulator, reejerey, 4);
    drive(&mut g, &[], triggered);
    assert!(g.current(reejerey).unwrap().tapped);
    assert_recoverable_pending(&g);
    settle(&mut g);
    assert_eq!(minus(&g, reejerey), 2.into());
    assert_eq!(pt(&g, reejerey), sized(3, 2));
    assert_eq!(intervening(&g, reejerey), [(true, true)]);
    assert_recoverable((&g).into());
}

/// Reluctant Dounguard: "This creature enters with two -1/-1 counters on
/// it. Whenever another creature you control enters while this creature has
/// a -1/-1 counter on it, remove a -1/-1 counter from this creature." A
/// Bears takes it to one counter. Raise the Alarm's two Soldiers enter
/// together while that counter is there, so both triggers go on the stack;
/// the first removes it and the second finds none to remove.
#[test]
fn dounguard_removes_what_is_left_and_then_nothing() {
    let mut definitions = compiled(&[RELUCTANT_DOUNGUARD], true);
    definitions.extend(compiled(&[RAISE_THE_ALARM], false));
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Reluctant Dounguard", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Raise the Alarm", 0, 0, true);
    for land in [
        "Plains", "Plains", "Plains", "Forest", "Plains", "Plains", "Plains",
    ] {
        setup = setup.permanent_or_hand(land, 0, 0, false);
    }
    let prepared = prepare(setup);
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    cast(&mut g, 0, &[3, 4, 5]);
    settle(&mut g);
    let dounguard = Driver::object(&g, 0);
    assert_eq!(pt(&g, dounguard), sized(2, 2));
    cast(&mut g, 1, &[6, 7]);
    drive(&mut g, &[], triggered);
    settle(&mut g);
    assert_eq!(minus(&g, dounguard), 1.into());
    assert_eq!(pt(&g, dounguard), sized(3, 3));

    cast(&mut g, 2, &[8, 9]);
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 2
            && g.state
                .rules
                .stack
                .iter()
                .all(|s| matches!(s.kind, StackKind::Triggered { .. }))
            && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_eq!(
        intervening(&g, dounguard),
        [(true, true), (true, true), (true, true)]
    );
    checked(&g);
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 1);
    assert_eq!(minus(&g, dounguard), 0.into());
    assert_eq!(pt(&g, dounguard), sized(4, 4));
    settle(&mut g);
    assert_eq!(minus(&g, dounguard), 0.into());
    assert_eq!(pt(&g, dounguard), sized(4, 4));
    assert_recoverable((&g).into());
}

/// With the Dounguard's trigger for a Bears on the stack, Restoration Angel
/// flickers it. The returned Dounguard is a new object with two new
/// counters (CR 400.7); neither the Bears' trigger nor the Angel's own
/// removes one from it, and neither fails.
#[test]
fn a_flickered_dounguard_keeps_its_new_counters() {
    let mut definitions = compiled(&[RELUCTANT_DOUNGUARD], true);
    definitions.extend(compiled(&[RESTORATION_ANGEL], false));
    let mut setup = board_with(definitions, TurnStep::PrecombatMain)
        .permanent_or_hand("Reluctant Dounguard", 0, 0, true)
        .permanent_or_hand("Grizzly Bears", 0, 0, true)
        .permanent_or_hand("Restoration Angel", 0, 0, true);
    for land in [
        "Plains", "Plains", "Plains", "Forest", "Plains", "Plains", "Plains", "Plains", "Plains",
    ] {
        setup = setup.permanent_or_hand(land, 0, 0, false);
    }
    let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
    cast(&mut g, 0, &[3, 4, 5]);
    settle(&mut g);
    let first = Driver::object(&g, 0);
    assert_eq!(minus(&g, first), 2.into());
    cast(&mut g, 1, &[6, 7]);
    drive(&mut g, &[], triggered);
    cast(&mut g, 2, &[8, 9, 10, 11]);
    for _ in 0..64 {
        let d = Driver::request(&mut g, u64::MAX);
        if g.state.rules.stack.is_empty() && matches!(d.reason, Reason::Priority) {
            break;
        }
        let answer = match &d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Targets { .. } => d.pick_one(&Candidate::Object { object: first }).unwrap(),
            Reason::OptionalEffect => d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    assert!(g.state.rules.stack.is_empty());
    let returned = Driver::object(&g, 0);
    assert_ne!(returned, first);
    assert_eq!(minus(&g, returned), 2.into());
    assert_eq!(pt(&g, returned), sized(2, 2));
    checked(&g);
    assert_recoverable((&g).into());
}
