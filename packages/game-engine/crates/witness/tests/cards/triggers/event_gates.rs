//! A printed "while" on a trigger event (CR 603.2): the ability triggers
//! only if the condition holds as the event occurs, and the condition is
//! never checked again. An intervening "if" is checked at both times
//! (CR 603.4). The board read is the one the attack declaration left
//! (CR 508.3a, 603.10).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const RAVENING_WARG: &str = record!("8060d231-7477-441d-b249-8e75aa1d7791");
const HEIR_OF_THE_WILDS: &str = record!("35cb88aa-6ed9-4a2d-9bbc-5937e1df4f4a");
const BRAZEN_BLADEMASTER: &str = record!("43c92618-0aae-41f8-aa39-393e5d6b5ff7");
const BURNING_SUN_CAVALRY: &str = record!("9da7e8b5-887d-4174-b7aa-982fd052fcd1");
const PUGNACIOUS_HAMMERSKULL: &str = record!("da989677-3647-46b8-aa56-b2cfb60f7a2a");
const AUTARCH_MAMMOTH: &str = record!("eb50b5f2-4840-4f90-9c85-40fc581be9c7");
const FURIOUS_FOREBEAR: &str = record!("4fb1d33f-a87d-46cf-a73e-882c3dbcb26f");
const RELUCTANT_DOUNGUARD: &str = record!("162dcfa0-36e4-41cd-8322-08e810ff04d4");
const BRIGHTFIELD_MUSTANG: &str = record!("1b05e355-38a5-4307-9d8b-e99ec30f8ed3");

/// One located rejection per gate class the event row doesn't read. The
/// designation and cast classes have no archive card that reaches them
/// (each rejects earlier, at the account or the block kind); the compiler
/// shows them (`event_gates_reject_designations_and_casts_by_name`).
#[test]
fn unread_gates_reject_by_class() {
    for (raw, reason) in [
        (AUTARCH_MAMMOTH, "trigger:event_gated:branch"),
        (FURIOUS_FOREBEAR, "trigger:event_gated:look_back"),
        (RELUCTANT_DOUNGUARD, "trigger:event_gated:source_state"),
        (
            BRIGHTFIELD_MUSTANG,
            "trigger:event_gated:subject_status:saddled",
        ),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, mtg_compiler::CompileResult::Unsupported { reason: r, .. } if r == reason),
            "{reason}: {result:?}"
        );
    }
}

/// The gated cards lower with the gate as the occurrence's condition and no
/// intervening "if"; Heir of the Wilds keeps its intervening "if".
#[test]
fn gates_lower_to_the_occurrence_condition() {
    for raw in [
        RAVENING_WARG,
        BRAZEN_BLADEMASTER,
        BURNING_SUN_CAVALRY,
        PUGNACIOUS_HAMMERSKULL,
    ] {
        let definition = compiled(&[raw], true).remove(0);
        let [ability] = definition.triggered.as_slice() else {
            panic!("one triggered ability: {}", definition.name);
        };
        assert!(
            ability.condition.match_if().is_some(),
            "{}",
            definition.name
        );
        assert!(ability.condition.intervening_if().is_none());
        assert!(
            definition
                .capabilities
                .contains(&Capability::TriggerEventConditionV1)
        );
        assert!(
            !definition
                .capabilities
                .contains(&Capability::TriggerTurnHistoryV1)
        );
    }
    let heir = compiled(&[HEIR_OF_THE_WILDS], true).remove(0);
    assert!(heir.triggered[0].condition.match_if().is_none());
    assert!(heir.triggered[0].condition.intervening_if().is_some());
}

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

/// CR 603.2: Giant Growth makes Grizzly Bears a 5/5. Cast before attackers
/// are declared, the Warg's gate holds as it attacks; cast after, the
/// attack has already happened without it.
#[test]
fn a_gate_reads_the_board_the_declaration_left() {
    for pumped_first in [true, false] {
        let setup = board(&[RAVENING_WARG], TurnStep::BeginningCombat)
            .permanent_or_hand("Ravening Warg", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Giant Growth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false);
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let (warg, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
        let before = life(&g, 0);
        let pump = |g: &mut Game| {
            Driver::cast(g, CardId(2));
            Driver::pick_object(g, bears);
            Driver::pay(g, &[3]);
            settle(g);
            assert_eq!(power(g, bears), Some(5.into()));
        };
        if pumped_first {
            pump(&mut g);
        }
        declared(&mut g, &[warg]);
        assert_eq!(triggered(&g), pumped_first);
        if !pumped_first {
            pump(&mut g);
        }
        settle(&mut g);
        assert_eq!(life(&g, 0), plus(&before, if pumped_first { 2 } else { 0 }));
        assert_eq!(intervening(&g, warg), [(true, pumped_first)]);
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

/// Brazen Blademaster: "Whenever this creature attacks while you control
/// two or more artifacts, it gets +2/+1 until end of turn." Its gate counts
/// noncreature artifacts.
#[test]
fn brazen_blademaster_counts_noncreature_artifacts() {
    for (rings, fires) in [(2, true), (1, false)] {
        let mut setup = board(&[BRAZEN_BLADEMASTER], TurnStep::BeginningCombat).permanent_or_hand(
            "Brazen Blademaster",
            0,
            0,
            false,
        );
        for _ in 0..rings {
            setup = setup.permanent_or_hand("Sol Ring", 0, 0, false);
        }
        let mut g = Game::with_trace(prepare(setup), TraceMode::Detailed);
        let blademaster = Driver::object(&g, 0);
        declared(&mut g, &[blademaster]);
        assert_eq!(triggered(&g), fires);
        checked(&g);
        settle(&mut g);
        let expected = if fires { 4 } else { 2 };
        assert_eq!(power(&g, blademaster), Some(expected.into()));
        assert_recoverable((&g).into());
    }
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
