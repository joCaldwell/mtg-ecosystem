//! CR 105.2, 202.2d, 608.2h: spell-color counts (including hybrid and countered last-known) and battlefield-color counts.
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const RAMOS: &str = record!("3ed41d2d-211b-4013-8562-8c64d54cc43a");
const HEROES: &str = record!("9f2f12cc-0adb-482d-bbce-05e4ce8850c4");
const BOROS_RECRUIT: &str = record!("00abb43b-550f-42d2-9049-61ac56ff5d8d");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");
const SOUL: &str = record!("eb014442-5935-4333-8078-ee4896dce653");

fn ramos_board() -> Game {
    setup(
        &[RAMOS, HEROES, BOROS_RECRUIT, COUNTERSPELL],
        "any; 0B Ramos, Dragon Engine; 0H Lightning Bolt; 0H Boros Recruit; 0H Sol Ring; 0H Heroes in a Half Shell; 0B Plains; 0B Island; 0B Swamp; 0B Mountain; 0B Forest; 1H Counterspell; 1B Island*2; libs Island*6",
    )
}

fn resolve_ramos(g: &mut Game) {
    let ramos = g.obj(0);
    for _ in 0..8 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority);
        if !g.state.rules.stack.iter().any(|e| e.source == Some(ramos)) && d.player == PlayerId(0) {
            return;
        }
        g.reply(&d, default_answer(&d));
    }
    panic!("Ramos trigger did not resolve");
}

#[test]
fn ramos_and_soul_of_ravnica_count_colors_on_stack_last_known_and_battlefield() {
    for raw in [RAMOS, HEROES, BOROS_RECRUIT, COUNTERSPELL, SOUL] {
        assert!(
            definition_tiers(&mtg_witness::lower(raw))
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
    }
    for (script, want) in [
        ("play 1 t=p1 pay=8 prio", "ctr 0:+1=1"),
        ("cast 2; hyb R; pay 8; req", "ctr 0:+1=2"),
        ("play 3 pay=9 prio", "ctr 0:+1=0"),
        ("play 4 pay=5..=9 prio", "ctr 0:+1=5"),
    ] {
        let mut g = ramos_board();
        exec(&mut g, script);
        assert!(
            g.state
                .rules
                .stack
                .iter()
                .any(|e| e.source == Some(g.obj(0)))
        );
        resolve_ramos(&mut g);
        check(&g, &format!("{want}; stack=1"));
        exec(&mut g, "recover");
    }

    // Countered Bolt: Ramos still reads 1 color from last-known stack info across restore.
    let mut g = ramos_board();
    let bolt = g.obj(1);
    exec(
        &mut g,
        "play 1 t=p1 pay=8 prio; pass; cast 10; t s0; pay 11..=12",
    );
    while g.state.rules.stack.len() > 1 {
        let d = Driver::request(&mut g, 1);
        g.reply(&d, default_answer(&d));
    }
    assert!(
        g.current(bolt).is_err()
            && g.state
                .rules
                .stack
                .iter()
                .any(|e| e.source == Some(g.obj(0)))
    );
    check(&g, "stack=1");
    assert_recoverable_pending(&g);
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    resolve_ramos(&mut g);
    exec(&mut g, "recover; chk ctr 0:+1=1; chk stack=0");

    // Soul of Ravnica: draws 4 distinct colors across permanents you control (restorable mid-stack).
    let mut g = setup(
        &[SOUL],
        "any; 0B Soul of Ravnica; 0B Storm Crow; 0B Grizzly Bears; 0B Kamahl, Pit Fighter; 0B Sol Ring; 0H Lightning Bolt; 0B Mountain; 0B Island*7; 1B Isamaru, Hound of Konda; 1B Typhoid Rats; 0B Glorious Anthem; 0H Giant Growth; 0B Forest; libs Island*6",
    );
    let soul = g.obj(0);
    let acts: Vec<_> = g
        .req()
        .candidates
        .iter()
        .filter_map(|c| match c {
            Candidate::Action {
                action: a @ Action::ActivateAbility { object, .. },
            } if *object == soul => Some(a.clone()),
            _ => None,
        })
        .collect();
    let [act] = acts.as_slice() else {
        panic!("Soul offers {acts:?}")
    };
    Driver::action(&mut g, act.clone());
    exec(&mut g, "pay 7..=13; req; chk stack=1");
    assert_recoverable_pending(&g);
    g = restore_snapshot(&g, &g.snapshot().unwrap());
    exec(&mut g, "settle; chk hand 0=6; chk hand 1=0");
}
