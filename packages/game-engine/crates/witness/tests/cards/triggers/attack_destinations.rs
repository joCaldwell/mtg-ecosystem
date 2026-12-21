//! Attack destinations & defending-seat binding: player vs planeswalker, Curses, Annihilator
//! after planeswalker leaves, and sacrificed-for-cost attacker excluded from exalted/training.
//! CR 506.2/4/5, 508.1b/k/m, 508.3a-e, 508.4-5, 608.2b/h.
use super::*;
use mtg_witness::{exec, record, setup};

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
    let d = g.pass_until(|_, d| d.reason == Reason::Attackers);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("expected attacker pick")
    };
    let picks = slots
        .iter()
        .map(|s| {
            attacks
                .iter()
                .find(|(a, _)| s.subject == d.index(&Candidate::Object { object: *a }))
                .map_or_else(Vec::new, |(_, t)| vec![d.index(t).unwrap()])
        })
        .collect();
    g.reply(&d, Answer::Pick { picks });
}

fn triggers_from(g: &Game, source: ObjectId) -> usize {
    g.state
        .rules
        .stack
        .iter()
        .filter(|i| i.source == Some(source) && matches!(i.kind, StackKind::Triggered { .. }))
        .count()
}

#[test]
fn attack_destinations_and_defending_seat_bindings() {
    let to = |n| Candidate::Player {
        player: PlayerId(n),
    };
    // Calculating Lich triggers only for directly attacked opponent (seat 2), not self (1) or Jace.
    let mut g = setup(
        &[LICH, JACE],
        "step=BeginCombat; 1B Calculating Lich; 2B Jace Beleren; 0B Grizzly Bears*3; libs Island*6",
    );
    let [lich, jace, b0, b1, b2] = [0, 1, 2, 3, 4].map(|i| g.obj(i));
    declare(
        &mut g,
        &[
            (b0, to(2)),
            (b1, to(1)),
            (b2, Candidate::Object { object: jace }),
        ],
    );
    drive(&mut g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_eq!(triggers_from(&g, lich), 1);
    exec(
        &mut g,
        "settle; chk life 0=40; chk life 1=40; chk life 2=39",
    );

    // Curses on seat 1: Disturbance once, Predation twice (player), neither for Jace.
    let mut g = setup(
        &[DISTURBANCE, PREDATION, JACE],
        "0H Curse of Disturbance; 0H Curse of Predation; 1B Jace Beleren; \
         0B Swamp; 0B Forest; 0B Plains*4; 0B Grizzly Bears*3; libs Island*6",
    );
    exec(
        &mut g,
        "play 0 t=p1 pay=3,5,6 check; play 1 t=p1 pay=4,7,8 check",
    );
    let [dist, pred, jace, b0, b1, b2] = [0, 1, 2, 9, 10, 11].map(|i| g.obj(i));
    declare(
        &mut g,
        &[
            (b0, to(1)),
            (b1, to(1)),
            (b2, Candidate::Object { object: jace }),
        ],
    );
    drive(&mut g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_eq!((triggers_from(&g, dist), triggers_from(&g, pred)), (1, 2));
    exec(
        &mut g,
        "settle; chk tok 0=1; chk tok 1=0; chk ctr 9:+1=1; chk ctr 10:+1=1; chk ctr 11:+1=0",
    );

    // Annihilator keeps defending seat 1 even after Rescue bounces attacked Jace.
    let mut g = setup(
        &[CRUSHER, JACE, RESCUE],
        "step=BeginCombat; 0B Ulamog's Crusher; 1B Jace Beleren; 1H Rescue; 1B Island; 1B Plains; 1B Forest; libs Island*6",
    );
    let (crusher, jace) = (g.obj(0), g.obj(1));
    declare(&mut g, &[(crusher, Candidate::Object { object: jace })]);
    drive(&mut g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
    exec(&mut g, "pass; play 2 t=1 pay=3 prio");
    drive(&mut g, &[], |g| {
        g.state.rules.stack.len() == 1 && g.current(jace).is_err()
    });
    exec(
        &mut g,
        "choice; pickc 3,4; settle; chk zone 3=G1; chk zone 4=G1; chk zone 5=B",
    );

    // Bears sacrificed to Phyrexian Tower to pay Baird's tax leaves Sharpshooter attacking alone.
    let mut g = setup(
        &[BAIRD, CATHEDRAL, SHARPSHOOTER, TOWER],
        "step=BeginCombat; 0B Apprentice Sharpshooter; 0B Grizzly Bears; 0B Cathedral of War; \
         0B Phyrexian Tower; 1B Baird, Steward of Argive; libs Island*6",
    );
    let (sharp, cathedral) = (g.obj(0), g.obj(2));
    exec(&mut g, "atk 0->1,1->1; mana 3");
    let abil = g.req();
    let sac = abil
        .pick_one(&Candidate::ManaAbility {
            ability: mtg_core::ManaAbilityIdentity::Printed { index: 1 },
        })
        .unwrap();
    g.reply(&abil, sac);
    exec(&mut g, "pickc 1; pay -");
    drive(&mut g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_eq!(
        (triggers_from(&g, cathedral), triggers_from(&g, sharp)),
        (1, 0)
    );
    exec(&mut g, "settle; chk pt 0=2/5; chk ctr 0:+1=0");
}

#[test]
fn grouped_attacks_attacking_whom_and_departed_destination() {
    const HERITAGE: &str = record!("5cdc4654-b8c5-4599-a1d2-9e9d5f6509cb");
    const ARACHNOGENESIS: &str = record!("b655bee5-52d3-467e-b16c-cfc2edf2b1a1");
    const SURFER: &str = record!("22640b75-8db6-4264-a4aa-9174c159a228");
    const SNARE: &str = record!(witness_only "52bd4331-67b6-4eb8-9566-e00359889fc6");
    mtg_witness::run_cases(&[(
        "split declaration triggers Duelist's Heritage once",
        &[HERITAGE],
        "1B Duelist's Heritage; 0B Grizzly Bears*3; libs Island*6",
        "atk 1->1,2->2; t 2; choice; restore; opt y; settle",
        "has_kw 2=double-strike; no_kw 1=double-strike; stack=0",
    )]);

    let to = |n| Candidate::Player {
        player: PlayerId(n),
    };
    let mut g = setup(
        &[ARACHNOGENESIS, SURFER, JACE],
        "step=BeginCombat; 0B Stampede Surfer; 0B Grizzly Bears*2; 1B Jace Beleren; \
         1H Arachnogenesis; 1B Forest*3; libs Island*6",
    );
    let [surfer, b0, b1, jace] = [0, 1, 2, 3].map(|i| g.obj(i));
    declare(
        &mut g,
        &[
            (surfer, to(1)),
            (b0, to(1)),
            (b1, Candidate::Object { object: jace }),
        ],
    );
    exec(
        &mut g,
        "settle_stack; pass; play 4 pay=5,6,7 check; chk tok 1:Spider Token=3",
    );

    // Attack continues when its planeswalker destination is bounced (CR 506.4c).
    let mut g = setup(
        &[SNARE, JACE, RESCUE],
        "step=BeginCombat; 0B Grizzly Bears; 1B Jace Beleren; 1B Soul Snare; 1H Rescue; 1B Island; 1B Plains; libs Island*6",
    );
    let [bear, jace] = [0, 1].map(|i| g.obj(i));
    declare(&mut g, &[(bear, Candidate::Object { object: jace })]);
    exec(
        &mut g,
        "pass; act 2; t 0; pay 5; play 3 t=1 pay=4 prio; pass 4; req; chk zone 1=H1; recover; settle; chk zone 0=B",
    );
    assert!(g.state.rules.combat.iter().any(|a| a.attacker == g.obj(0)));
}
