//! CR 109.2b, 115.2b, 400.7a, 601.2c, 602.2b, 608.2b, 611.2c, 702.16b: cross-zone spell/permanent targets & color changes.
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run_cases, setup};

const VENSER: &str = record!("0f41cefc-d6ff-4db7-ba35-502b7e081de1");
const UNSUBSTANTIATE: &str = record!("c387f46f-ad91-4964-8dc6-acefe537fe3c");
const REPRIEVE: &str = record!("f0449cbd-855c-4c20-a1f5-f76a395d8d39");
const VERDICT: &str = record!("0230de18-8d15-4cfa-9d42-7ccddd9f9570");
const THINK_TWICE: &str = record!("fa85c5a2-8e83-4624-a35a-a0bbf17ecbb4");
const TWINCAST: &str = record!("8f878efc-850f-43d2-a6fe-5ea8d1dd5afb");
const CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const CHAOSLACE: &str = record!("08842aa3-f923-46e9-a106-f542331e9cc1");
const ERSATZ_GNOMES: &str = record!("ea016b84-7f77-42e7-bd14-2e62a1e35f3b");
const CRIMSON_ACOLYTE: &str = record!("969626f0-19d9-47ae-8766-4d59269e389c");
const VODALIAN_MYSTIC: &str = record!("c7feecf0-5229-4c12-806a-16c9ab38e147");
const GOBLIN_PILEDRIVER: &str = record!("4d74d12b-1ffb-482f-8bac-635a8d4d32e9");
const GAINSAY: &str = record!("5115eb6b-efae-4561-912a-f7909cc75775");
const BLIND_SEER: &str = record!("f905b72d-734a-44e8-b118-c8de889994a9");
const EIGHT_AND_A_HALF_TAILS: &str = record!("01c8d29f-4924-4d55-80bc-0c0c06bcb733");

fn check_stack_label(g: &Game, d: &Decision<Rules>, stack: StackId, label: &str) {
    let i = d.index(&Candidate::Stack { stack }).unwrap() as usize;
    let seen = super::checked_decision_labels(g, d);
    let Candidate::Stack { stack } = &seen.decision.unwrap().candidates[i] else {
        panic!("stack tag")
    };
    assert!(
        seen.view
            .stack
            .iter()
            .any(|c| c.handle.as_ref() == Some(stack))
    );
    assert_eq!(seen.decision_context.unwrap().candidates[i].text, label);
}

#[test]
fn stack_publications_follow_the_committed_resolution() {
    use VisibleStackOutcome::*;
    use VisibleTableEvent::*;
    let mut g = setup(
        &[REPRIEVE, THINK_TWICE, COUNTERSPELL],
        "any; profile=cross-zone-targets; unstarted; 0H Think Twice; 1H Reprieve; 0H Counterspell; 0B Island*4; 1B Plains*2; libs Forest*6",
    );
    exec(&mut g, "cast 0; pay 3,4; pass; req");
    assert_eq!(g.observe_seat(1).view.passed, [PlayerId(0)]);
    exec(&mut g, "cast 1");
    let (_, events) = g.advance_with_table_events(Budget::unlimited());
    assert!(matches!(events[0].as_slice(), [Pushed { .. }]));
    assert!(g.observe_seat(1).view.passed.is_empty());
    exec(&mut g, "t s0; pay 7,8; pass 3; req");
    let mut counter = g.fork();
    exec(&mut g, "pass");
    let (_, events) = g.advance_with_table_events(Budget::unlimited());
    check(&g, "zone 0=H0; hand 1=1");
    for (viewer, seat) in events.into_iter().enumerate() {
        assert!(
            matches!(seat.as_slice(), [
            Resolving { handle, .. },
            Departed { outcome: Removed, destination: Some(Zone::Hand { owner: PlayerId(0) }), successor, .. },
            Batch { cause: VisibleBatchCause::Resolution { stack } },
            Drawn { player: PlayerId(1), count },
            Departed { outcome: Resolved, destination: Some(Zone::Graveyard { owner: PlayerId(1) }), .. }
        ] if *count == 1.into() && stack == handle && successor.is_some() == (viewer == 0)),
            "{seat:?}"
        );
    }
    g.checked_recoverable();
    exec(&mut counter, "cast 2; t s0; pay 5,6; pass 4");
    let (_, events) = counter.advance_with_table_events(Budget::unlimited());
    assert!(
        matches!(events[0].as_slice(), [
        Resolving { .. }, Departed { outcome: Countered { by }, destination: Some(Zone::Graveyard { .. }), .. },
        Departed { handle, outcome: Resolved, .. }
    ] if by == handle),
        "{events:?}"
    );
    exec(&mut counter, "pass 4");
    let (_, events) = counter.advance_with_table_events(Budget::unlimited());
    assert!(matches!(
        events[0].as_slice(),
        [
            Resolving { .. },
            Departed {
                outcome: Fizzled,
                ..
            }
        ]
    ));
    check(&counter, "zone 0=G0; hand 1=0");
    counter.checked_recoverable();
}

#[test]
fn activated_spell_or_permanent_scenarios() {
    run_cases(&[
        (
            "blind seer colors spell on stack",
            &[BLIND_SEER, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0B Blind Seer; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
            "cast 1; pay 4,5; act 0; chk reason=Targets; t s0; pay 3,6; pass 4; col B; req",
            "col 1=B",
        ),
        (
            "blind seer colors permanent",
            &[BLIND_SEER, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0B Blind Seer; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
            "act 0; chk reason=Targets; t 2; pay 3,6; pass 4; col B; req",
            "col 2=B",
        ),
        (
            "eight-and-a-half-tails colors spell on stack",
            &[EIGHT_AND_A_HALF_TAILS, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0B Eight-and-a-Half-Tails; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
            "cast 1; pay 4,5; act 0.1; chk reason=Targets; t s0; pay 6; pass 4; req",
            "col 1=W",
        ),
        (
            "eight-and-a-half-tails colors permanent",
            &[EIGHT_AND_A_HALF_TAILS, CRIMSON_ACOLYTE],
            "any; profile=cross-zone-targets; unstarted; 0B Eight-and-a-Half-Tails; 0H Grizzly Bears; 1B Crimson Acolyte; 0B Island; 0B Forest*2; 0B Plains; libs Forest*6",
            "act 0.1; chk reason=Targets; t 2; pay 6; pass 4; req",
            "col 2=W",
        ),
    ]);
}

#[test]
fn venser_face_down_bounce_commander_return_and_twincast_retarget() {
    // Venser targets uncounterable Supreme Verdict on stack, Sol Ring, or self + stack label check.
    let mut g = setup(
        &[VENSER, VERDICT],
        "any; profile=cross-zone-targets; unstarted; 1H Venser, Shaper Savant; 0H Supreme Verdict; 0>1B Sol Ring; 0B Plains*2; 0B Island*2; 1B Island*4; libs Forest*6",
    );
    exec(&mut g, "cast 1; pay 3..=6");
    let verdict = g.state.rules.stack.last().unwrap().id;
    exec(
        &mut g,
        "pass; cast 0; pay 7..=10; pass 4; req; chk reason=1:Targets; chk offer_count=11; recover",
    );
    check_stack_label(&g, &g.next_test_decision(), verdict, "Supreme Verdict");
    let snap = g.snapshot().unwrap();
    for (target, expected) in [
        ("s0", "chk zone 1=H0; chk stack=0"),
        ("2", "chk zone 2=H0; chk stack=1"),
        ("0", "chk zone 0=H1; chk stack=1"),
    ] {
        let mut f = restore_snapshot(&g, &snap);
        exec(
            &mut f,
            &format!(
                "t {target}; req; chk reason=Priority; recover; pass 4; req; chk reason=0:Priority; {expected}; recover"
            ),
        );
    }

    // Unsubstantiate on stack vs battlefield commander -> CommanderReturn with single zone_change actual.
    for on_stack in [false, true] {
        let mut g = setup(
            &[UNSUBSTANTIATE],
            &format!(
                "any; profile=cross-zone-targets; unstarted; 1H Unsubstantiate; 0{}! Isamaru, Hound of Konda; 0B Plains; 1B Island*2; libs Forest*6",
                if on_stack { "H" } else { "B" }
            ),
        );
        exec(
            &mut g,
            if on_stack {
                "cast 1; pay 2; pass; cast 0; t s0; pay 3,4; pass 4; req"
            } else {
                "pass; cast 0; t 1; pay 3,4; pass 4; req"
            },
        );
        let d = g.next_test_decision();
        assert!(
            d.player == PlayerId(0)
                && matches!(
                    d.reason,
                    Reason::CommanderReturn {
                        destination: Zone::Hand { owner: PlayerId(0) },
                        ..
                    }
                )
        );
        exec(&mut g, "recover");
        let snap = g.snapshot().unwrap();
        for (flag, dest) in [("dest", "H0"), ("cmd", "C0")] {
            let mut f = restore_snapshot(&g, &snap);
            assert_eq!(f.req(), d);
            f.actual_journal = Some(Box::default());
            exec(
                &mut f,
                &format!(
                    "flag {flag}; req; chk reason=Priority; chk zone 1={dest}; chk stack=0; recover"
                ),
            );
            assert_eq!(
                f.actual_journal
                    .as_ref()
                    .unwrap()
                    .actuals
                    .iter()
                    .filter(|a| a
                        .zone_change()
                        .is_some_and(|m| m.previous.card == CardId(1)))
                    .count(),
                1
            );
        }
    }

    // Face-down spell label & reveal on bounce.
    let mut g = setup(
        &[UNSUBSTANTIATE, CAVERN],
        "any; profile=cross-zone-targets; unstarted; 0H Zoetic Cavern; 1H Unsubstantiate; 0B Island*3; 1B Island*2; 0H Sol Ring; libs Forest*6",
    );
    exec(&mut g, "cast_down 0; pay 2..=4");
    let spell = g.state.rules.stack.last().unwrap().id;
    exec(&mut g, "pass; cast 1; req");
    check_stack_label(&g, &g.next_test_decision(), spell, "Face-down spell");
    assert!(g.observe_seat(1).view.known_searched_hand.is_empty());
    exec(
        &mut g,
        "t s0; pay 5,6; pass 4; req; chk reason=Priority; chk zone 0=H0; chk face_down 0=n; recover",
    );
    let oid = "3763de30-28e1-4689-a71c-07d2fea3a466";
    for v in g.live_players() {
        let s = g.observe_seat(v.0);
        assert_eq!(s.view.known_searched_hand, [(PlayerId(0), oid.to_owned())]);
        assert_eq!(
            s.view
                .objects
                .iter()
                .any(|r| r.oracle_id == oid && r.zone == Zone::Hand { owner: PlayerId(0) }),
            v == PlayerId(0)
        );
    }

    // Twincast copying Unsubstantiate can retarget between spell and creature branches.
    for orig_stack in [false, true] {
        let mut g = setup(
            &[UNSUBSTANTIATE, THINK_TWICE, TWINCAST],
            "any; profile=cross-zone-targets; unstarted; 0H Think Twice; 0H Twincast; 1H Unsubstantiate; 0B Grizzly Bears; 0B Sol Ring; 0B Island*4; 1B Island*2; libs Forest*6",
        );
        exec(
            &mut g,
            &format!(
                "cast 0; pay 5,6; pass; cast 2; t {}; pay 9,10; pass 3; cast 1; t s1; pay 7,8; pass 4; req; chk reason=ResolveEntityChoice; chk has_offer=s1; chk no_offer=4; recover",
                if orig_stack { "s0" } else { "3" }
            ),
        );
        check(
            &g,
            if orig_stack {
                "has_offer=3"
            } else {
                "no_offer=3"
            },
        );
        let snap = g.snapshot().unwrap();
        for (retarget, expected) in [
            (
                if orig_stack { "3" } else { "s0" },
                if orig_stack { "zone 3=H0" } else { "zone 0=H0" },
            ),
            ("s1", "zone 2=H1"),
        ] {
            let mut f = restore_snapshot(&g, &snap);
            exec(
                &mut f,
                &format!(
                    "t {retarget}; req; chk reason=Priority; chk stack=3; recover; pass 4; req; chk reason=Priority; chk {expected}; recover"
                ),
            );
        }
    }
}

#[test]
fn spell_color_changes_carry_to_protection_counterspells_and_permanents() {
    // Chaoslace red -> Crimson Acolyte protection fizzles Unsummon; Ersatz Gnomes colorless persists onto permanent.
    let mut g = setup(
        &[CHAOSLACE, ERSATZ_GNOMES, CRIMSON_ACOLYTE],
        "any; profile=cross-zone-targets; unstarted; 0H Unsummon; 1H Chaoslace; 1B Crimson Acolyte; 0H Grizzly Bears; 0H Glorious Anthem; 0B Ersatz Gnomes*2; 0B Island; 0B Forest*2; 0B Plains*3; 1B Mountain; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 0; t 2; pay 7; pass; cast 1; t s0; pay 13; pass 4; req; chk col 0=R",
    );
    let vis = g
        .observe_seat(1)
        .view
        .objects
        .into_iter()
        .find(|o| o.zone == Zone::Stack)
        .unwrap();
    assert_eq!(vis.characteristics.unwrap().colors, [Color::R]);
    exec(&mut g, "pass 4; req; chk zone 0=G0; chk zone 2=B");
    for (card, col, gnome, pay) in [(3, "G", 5, "8,9"), (4, "W", 6, "10..=12")] {
        exec(
            &mut g,
            &format!(
                "cast {card}; pay {pay}; chk col {card}={col}; act {gnome}; t s0; pass 4; req; chk col {card}=-; pass 4; req; chk zone {card}=B; chk col {card}=-; chk inc {card}=2"
            ),
        );
    }
    exec(&mut g, "recover");

    // Vodalian Mystic makes Bolt blue -> fizzles against Goblin Piledriver's protection from blue, or countered by Gainsay.
    let mut g = setup(
        &[VODALIAN_MYSTIC, GOBLIN_PILEDRIVER, GAINSAY],
        "any; profile=cross-zone-targets; unstarted; 0H Lightning Bolt; 0B Vodalian Mystic; 1B Goblin Piledriver; 1H Gainsay; 0B Mountain; 1B Island*2; libs Forest*6",
    );
    exec(
        &mut g,
        "cast 0; t 2; pay 4; act 1; t s0; pass 4; col U; req; chk col 0=U",
    );
    let snap = g.snapshot().unwrap();
    for counter in [false, true] {
        let mut f = restore_snapshot(&g, &snap);
        exec(
            &mut f,
            if counter {
                "pass; cast 3; t s0; pay 5,6; pass 4; req; chk stack=0; chk zone 0=G0; chk zone 2=B"
            } else {
                "pass 4; req; chk stack=0; chk zone 0=G0; chk zone 2=B"
            },
        );
    }
}
