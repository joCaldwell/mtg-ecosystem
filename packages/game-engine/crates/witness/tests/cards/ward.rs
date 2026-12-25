//! Ward: mana & life costs on spells and activated abilities, separate multiple ward instances
//! (CR 702.21b), and distinct trigger-event handles for storm copies. CR 118.12a, 119.4, 701.6, 702.21.
use mtg_contracts::kir::EventPattern;
use mtg_core::{TriggerEventRead, testkit::*};
use mtg_witness::{check, exec, record, setup};

const TOMAKUL_HONOR_GUARD: &str = record!("b68cf4e6-205e-40b6-b28b-f4b7d8af7017");
const OWLIN_SHIELDMAGE: &str = record!("50c477c1-8457-40f6-bba9-1a4ba0862178");
const GRAPESHOT: &str = record!("ebd2d760-5ad8-4027-b124-171822f3edfe");

fn answer_ward(g: &mut Game, pay: Option<&str>) {
    let d = g.next_choice();
    assert!(d.player == PlayerId(0) && d.reason == Reason::OptionalEffect);
    assert_restorable(g);
    // CR 118.12: seat 1 sees seat 0 paying for ward.
    check(g, "choosing 1=0,0,0,p");
    let cmd = match pay {
        Some("") => "opt y",
        Some(l) => &format!("opt y; pay {l}"),
        None => "opt n",
    };
    exec(g, cmd);
}

#[test]
fn ward_spells_abilities_multiple_instances_and_storm_copies() {
    for pay in [false, true] {
        let mut g = setup(
            &[TOMAKUL_HONOR_GUARD],
            "any; seed=31; 0H Unsummon; 0B Island*3; 1B Tomakul Honor Guard; libs Island*6",
        );
        exec(&mut g, "cast 0; t 4; req; chk choosing 1=0,0,0,p; pay 1");
        assert!(g.state.rules.stack.len() == 2 && g.state.rules.stack[1].controller == PlayerId(1));
        answer_ward(&mut g, pay.then_some("2,3"));
        exec(&mut g, "settle");
        check(
            &g,
            if pay {
                "zone 4=H1; zone 0=G0"
            } else {
                "zone 4=B; zone 0=G0"
            },
        );

        let mut g = setup(
            &[OWLIN_SHIELDMAGE],
            "any; seed=31; 0B Icy Manipulator; 0B Island; 1B Owlin Shieldmage; libs Island*6",
        );
        exec(&mut g, "act 0; t 2; pay 1");
        check(&g, "stack=2");
        answer_ward(&mut g, pay.then_some(""));
        exec(&mut g, "settle");
        check(
            &g,
            if pay {
                "tap 2=y; life 0=37"
            } else {
                "tap 2=n; life 0=40"
            },
        );
    }

    let ward_idx = |d: &Definition| {
        d.triggered
            .iter()
            .position(|t| {
                matches!(
                    t.condition.event(),
                    Some(EventPattern::BecomesTarget { .. })
                )
            })
            .unwrap()
    };
    let mut guard = mtg_witness::lower(TOMAKUL_HONOR_GUARD);
    let idx = ward_idx(&guard);
    let [
        Instruction::Kernel {
            source_block: sb, ..
        },
        ..,
    ] = guard.triggered[idx].program.instructions[..]
    else {
        panic!()
    };
    let owlin = mtg_witness::lower(OWLIN_SHIELDMAGE);
    let mut life_w = owlin.triggered[ward_idx(&owlin)].clone();
    for Instruction::Kernel { source_block, .. } in &mut life_w.program.instructions {
        *source_block = sb;
    }
    let labels = guard.source_labels.as_mut().unwrap();
    labels.triggered.push(labels.triggered[idx]);
    guard.triggered.push(life_w);
    guard.validate().unwrap();
    let cat = mtg_witness::catalog_defs([guard]);

    for pay_all in [true, false] {
        let mut g = Board::from_catalog(cat.clone(), "r5-double-ward")
            .hand(0, "Unsummon")
            .battlefield_n(0, "Island", 3)
            .battlefield(1, "Tomakul Honor Guard")
            .libraries("Island", 6)
            .seed([31; 32])
            .game(TraceMode::Detailed);
        exec(
            &mut g,
            "cast 0; t 4; pay 1; req; restore; chk reason=1:OrderTriggers; chk choosing 0=1,1,0; chk offer_count=2; order 0,1",
        );
        assert!(
            g.req().reason == Reason::Priority
                && g.state.rules.stack.len() == 3
                && g.state.rules.stack[1..]
                    .iter()
                    .all(|e| e.controller == PlayerId(1))
        );
        let mut paid = vec![];
        for r in 0..2 {
            if !pay_all && r == 1 {
                answer_ward(&mut g, None);
                break;
            }
            let before = g.life(0);
            answer_ward(&mut g, Some(""));
            if g.req().reason == (Reason::Mana { source: None }) {
                exec(&mut g, "pay 2,3");
                paid.push("mana");
            } else {
                let mut want = before.clone();
                want.add(&Quantity::from(-3));
                assert_eq!(g.life(0), want);
                paid.push("life");
            }
        }
        if pay_all {
            paid.sort_unstable();
            assert_eq!(paid, ["life", "mana"]);
        }
        exec(&mut g, "settle");
        check(
            &g,
            if pay_all {
                "zone 0=G0; zone 4=H1; life 0=37"
            } else {
                "zone 0=G0; zone 4=B"
            },
        );
    }

    let mut g = setup(
        &[TOMAKUL_HONOR_GUARD, GRAPESHOT],
        "any; seed=31; 0H Lightning Bolt*2; 0H Grapeshot; 1B Tomakul Honor Guard; 0B Mountain*6; libs Island*6",
    );
    exec(
        &mut g,
        "play 0 t=p2 pay=4 check; play 1 t=p2 pay=5 check; play 2 t=p2 pay=6,7 prio; choice; pickc 3; choice; pickc 3; choice; req; restore; chk reason=1:OrderTriggers",
    );
    let obs = g.observe_seat(1);
    let handles: Vec<_> = obs
        .decision_context
        .unwrap()
        .candidates
        .into_iter()
        .map(|lbl| {
            let [TriggerEventRead::Stack { stack, gone: false }] = lbl.event_reads.as_slice()
            else {
                panic!("{lbl:?}")
            };
            assert_eq!(
                obs.view
                    .stack
                    .iter()
                    .filter(|r| r.handle.as_ref() == Some(stack))
                    .count(),
                1
            );
            stack.clone()
        })
        .collect();
    assert!(handles.len() == 2 && handles[0] != handles[1]);
    exec(&mut g, "recover; order 0,1");
    answer_ward(&mut g, None);
    answer_ward(&mut g, Some("8,9"));
    assert_eq!(g.req().reason, Reason::Priority);
    let surv = g.observe_seat(1);
    let copies: Vec<_> = surv.view.stack.iter().filter(|r| r.copy).collect();
    assert!(copies.len() == 1 && copies[0].handle.as_ref() == Some(&handles[0]));
    // CR 707.10: a copy is never cast, so its row is complete.
    assert!(copies[0].cast_complete);
    exec(&mut g, "settle");
    check(&g, "zone 3=G1");
}

/// CR 702.21a, 118.3, 118.12a: Murder's controller pays with their own object.
#[test]
fn ward_costs_an_object() {
    let dreadsire = record!("2afefaab-c614-4fca-afba-d8d206d9a8b9");
    let snatcher = record!("371762f6-e07b-4c0e-a4ee-6c35a3809eb6");
    mtg_witness::run_cases(&[
        (
            "sacrifice a nonland with mana value one",
            &[dreadsire],
            "any; 0H Murder; 0B Swamp*3; 1B Ulamog's Dreadsire; 0B Sol Ring",
            "cast 0; t 4; pay 1,2,3; choice; chk reason=0:OptionalEffect; chk offer_objs=5; recover; pickc 5; settle",
            "zone 5=G0; zone 4=G1; zone 0=G0",
        ),
        (
            "only zero mana value lands, counter Murder",
            &[dreadsire],
            "any; 0H Murder; 0B Swamp*3; 1B Ulamog's Dreadsire",
            "cast 0; t 4; pay 1,2,3; settle",
            "zone 4=B; zone 0=G0",
        ),
        (
            "only the payer sees their discard choices",
            &[snatcher],
            "any; 0H Murder; 0B Swamp*3; 1B Spectral Snatcher; 0H Forest; 0H Island; 1H Plains",
            "cast 0; t 4; pay 1,2,3; choice; chk private 0=0; chk offer_objs=5,6; recover; pickc 6; settle",
            "zone 6=G0; zone 5=H0; zone 7=H1; zone 4=G1",
        ),
    ]);
}
