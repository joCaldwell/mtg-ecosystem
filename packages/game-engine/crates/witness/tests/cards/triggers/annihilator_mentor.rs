//! Annihilator (CR 702.86, 508.5) and mentor (CR 702.134, 608.2b, 113.7a): defending player /
//! planeswalker controller sacrifices N; mentor offers lesser attackers and rechecks departed LKI.
use super::*;
use mtg_witness::{check, exec, record, setup};

const ULAMOGS_CRUSHER: &str = record!("597bce51-af89-4d13-9a97-667b4f4f4694");
const HAMMER_DROPPER: &str = record!("088c9fa7-65ec-48c6-90cc-9087bc9df43e");
const BLADE_INSTRUCTOR: &str = record!("77cff683-013c-4568-8ae0-f86ef0590fe1");

#[test]
fn annihilator_and_mentor_triggers_and_lki_recheck() {
    // Annihilator 2 attacking seat 1: asks only seat 1 for 2 of its 3 permanents (not seat 2's).
    let mut g = setup(
        &[ULAMOGS_CRUSHER],
        "step=BeginCombat; 0B Ulamog's Crusher; 1B Grizzly Bears; 1B Island*2; 2B Grizzly Bears; libs Island*6",
    );
    exec(&mut g, "atk 0->1; req");
    assert_eq!(
        g.state
            .rules
            .stack
            .iter()
            .filter(|s| s.source == Some(g.obj(0)))
            .count(),
        1
    );
    exec(&mut g, "restore; choice");
    let d = g.expect_decision(1, Reason::Sacrifice);
    assert_eq!(
        (d.required_count(), d.objects_offered()),
        (2, vec![g.obj(1), g.obj(2), g.obj(3)])
    );
    exec(&mut g, "pickc 1,3; settle");
    check(&g, "zone 1=G1; zone 3=G1; zone 2=B; zone 4=B");

    // Annihilator 2 attacking planeswalker Jace: asks Jace's controller (seat 1), Jace is offered.
    let mut g = setup(
        &[ULAMOGS_CRUSHER, crate::planeswalker::JACE],
        "step=BeginCombat; 0B Ulamog's Crusher; 1B Jace Beleren; 1B Island; 1B Grizzly Bears; 2B Island; libs Island*6",
    );
    let d = crate::evasion::until(&mut g, &Reason::Attackers);
    let def = d.index(&Candidate::Object { object: g.obj(1) }).unwrap();
    g.reply(
        &d,
        Answer::Pick {
            picks: vec![vec![def]],
        },
    );
    exec(&mut g, "choice");
    let d = g.expect_decision(1, Reason::Sacrifice);
    assert_eq!(
        (d.required_count(), d.objects_offered()),
        (2, vec![g.obj(1), g.obj(2), g.obj(3)])
    );
    exec(&mut g, "pickc 1,2; settle");
    check(&g, "zone 1=G1; zone 4=B");

    // Mentor: Hammer Dropper (5) offers [Instructor(3), Bears(2)], Instructor offers [Bears(2)],
    // never self, Crusher(8), or Bears at home.
    let mut g = setup(
        &[HAMMER_DROPPER, BLADE_INSTRUCTOR, ULAMOGS_CRUSHER],
        "step=BeginCombat; 0B Hammer Dropper; 0B Blade Instructor; 0B Grizzly Bears; \
         0B Ulamog's Crusher; 0B Grizzly Bears; libs Island*6",
    );
    let (instructor, bears, home) = (g.obj(1), g.obj(2), g.obj(4));
    exec(&mut g, "atk 0->1,1->1,2->1,3->1");
    let mut offered = vec![];
    loop {
        let d = g.req();
        match d.reason {
            Reason::Priority => break,
            Reason::OrderTriggers => exec(&mut g, "order 0,1,2"),
            Reason::Targets { .. } => {
                let mut objs = d.objects_offered();
                let pick = if objs.contains(&instructor) {
                    instructor
                } else {
                    bears
                };
                g.reply(&d, d.targets(vec![pick]));
                objs.sort();
                offered.push(objs);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    offered.sort_by_key(|o| std::cmp::Reverse(o.len()));
    assert_eq!(offered, [vec![instructor, bears], vec![bears]]);
    assert!(!offered.concat().contains(&home));
    exec(&mut g, "restore; settle");
    check(&g, "ctr 0:+1=0; ctr 1:+1=1; ctr 2:+1=1; ctr 3:+1=0");

    // Mentor LKI: Disfigure kills Hammer Dropper as 3/0 -> LKI power 3 still mentors Bears (2), not Instructor (3).
    for (attacker, counters) in [("Grizzly Bears", 1), ("Blade Instructor", 0)] {
        let mut g = setup(
            &[HAMMER_DROPPER, BLADE_INSTRUCTOR],
            &format!(
                "step=BeginCombat; 0B Hammer Dropper; 0B {attacker}; 0B Swamp; 0H Disfigure; libs Island*6"
            ),
        );
        exec(&mut g, "atk 0->1,1->1");
        if g.req().reason == Reason::OrderTriggers {
            exec(&mut g, "order 0,1");
        }
        exec(&mut g, "t 1");
        check(&g, "stack=1");
        exec(&mut g, "play 3 t=0 pay=2 prio; settle");
        check(&g, &format!("zone 0=G0; ctr 1:+1={counters}"));
    }
}
