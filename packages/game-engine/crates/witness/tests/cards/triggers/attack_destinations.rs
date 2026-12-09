//! Attack destinations & defending-seat binding: player vs planeswalker, Curses, Annihilator
//! after planeswalker leaves, and sacrificed-for-cost attacker excluded from exalted/training.
//! CR 506.5, 508.1b/k, 508.3a-e, 508.5, 702.149a.
use super::*;
use mtg_witness::{check, exec, record, setup};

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
    // Calculating Lich triggers only for directly attacked opponent (seat 2), not self (1) or Jace.
    let mut g = setup(
        &[LICH, JACE],
        "step=BeginCombat; 1B Calculating Lich; 2B Jace Beleren; 0B Grizzly Bears*3; libs Island*6",
    );
    let [lich, jace, b0, b1, b2] = [0, 1, 2, 3, 4].map(|i| g.obj(i));
    declare(
        &mut g,
        &[
            (
                b0,
                Candidate::Player {
                    player: PlayerId(2),
                },
            ),
            (
                b1,
                Candidate::Player {
                    player: PlayerId(1),
                },
            ),
            (b2, Candidate::Object { object: jace }),
        ],
    );
    drive(&mut g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_eq!(triggers_from(&g, lich), 1);
    assert_recoverable_pending(&g);
    exec(&mut g, "settle");
    check(&g, "life 0=40; life 1=40; life 2=39");

    // Curses on seat 1: Disturbance triggers once (player attacked), Predation twice (2 bears -> player),
    // neither triggers for 3rd bear attacking Jace.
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
            (
                b0,
                Candidate::Player {
                    player: PlayerId(1),
                },
            ),
            (
                b1,
                Candidate::Player {
                    player: PlayerId(1),
                },
            ),
            (b2, Candidate::Object { object: jace }),
        ],
    );
    drive(&mut g, &[], |g| {
        g.state.rules.pending_triggers.is_empty() && matches!(g.state.rules.frame, Frame::Priority)
    });
    assert_eq!((triggers_from(&g, dist), triggers_from(&g, pred)), (1, 2));
    assert_recoverable_pending(&g);
    exec(&mut g, "settle");
    check(&g, "tok 0=1; tok 1=0; ctr 9:+1=1; ctr 10:+1=1; ctr 11:+1=0");

    // Annihilator keeps defending seat 1 even after Rescue bounces attacked Jace in response.
    let mut g = setup(
        &[CRUSHER, JACE, RESCUE],
        "step=BeginCombat; 0B Ulamog's Crusher; 1B Jace Beleren; 1H Rescue; 1B Island; 1B Plains; libs Island*6",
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
    assert_eq!(triggers_from(&g, crusher), 1);
    assert_recoverable_pending(&g);
    exec(&mut g, "choice");
    let d = g.expect_decision(1, Reason::Sacrifice);
    assert_eq!(d.objects_offered(), [g.obj(3), g.obj(4)]);
    assert_recoverable_pending(&g);
    exec(&mut g, "pickc 3,4; settle");
    check(&g, "zone 3=G1; zone 4=G1");

    // Bears sacrificed to Phyrexian Tower to pay Baird's attack tax leaves Sharpshooter attacking alone
    // (Cathedral exalted triggers, Sharpshooter training does not).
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
        (g.state.rules.combat.len(), g.state.rules.combat[0].attacker),
        (1, sharp)
    );
    assert_eq!(
        (triggers_from(&g, cathedral), triggers_from(&g, sharp)),
        (1, 0)
    );
    assert_recoverable_pending(&g);
    exec(&mut g, "settle");
    check(&g, "pt 0=2/5; ctr 0:+1=0");
}
