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
const BUTCHER: &str = record!("d254514b-0688-4f05-9473-3090a2ce7ced");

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
    assert_eq!(triggers_from(&g, crusher), 1);
    assert_recoverable_pending(&g);
    exec(&mut g, "choice");
    let d = g.expect_decision(1, Reason::Sacrifice);
    assert_eq!(d.objects_offered(), [g.obj(3), g.obj(4), g.obj(5)]);
    assert_recoverable_pending(&g);
    exec(&mut g, "pickc 3,4; settle");
    check(&g, "zone 3=G1; zone 4=G1; zone 5=B");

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

/// CR 508.1m, 603.5, 608.2h, 301.5a/d: one frozen declaration, live resolution counts.
#[test]
fn grouped_attacks_and_equipped_counts() {
    const PROTOTYPE: &str = record!("405a54b3-fb9f-4503-a4fc-3ba6a5e58205");
    const FERRY: &str = record!("09726c3d-f700-4bf4-a9e7-326fe41b0a4a");
    const BEQUEATHAL: &str = record!("2a9054ce-7276-4030-901a-cf6aa18f2b62");
    const BATTLEGROWTH: &str = record!("650bf82e-7f83-470c-bf4a-34281bfe9341");
    const GROWTH: &str = record!("5748ebf1-24e3-499d-ab7c-c2cebd462a24");
    const BARRET: &str = record!("913672bc-cc88-4964-a331-7dbce40f2bda");
    const JOR: &str = record!("967897db-a34b-493c-bd48-04e2650902d2");
    const HERITAGE: &str = record!("5cdc4654-b8c5-4599-a1d2-9e9d5f6509cb");
    const CLOUD: &str = record!("653f0452-5802-4639-86c2-1500c3964fcb");
    const THEFT: &str = record!("9b22cc97-003f-4227-acdc-7a0857674b67");
    const MANTLE: &str = record!("c1121b83-1ba2-473d-89c9-e3bbd4529072");
    mtg_witness::run_cases(&[
        (
            "another player's split declaration gives one target followed by one may",
            &[HERITAGE],
            "1B Duelist's Heritage; 0B Grizzly Bears*3; libs Island*6",
            "atk 1->1,2->2; t 2; choice; restore; opt y; settle",
            "has_kw 2=double-strike; no_kw 1=double-strike; stack=0",
        ),
        (
            "target gone before the may",
            &[HERITAGE, RESCUE],
            "0B Duelist's Heritage; 0B Grizzly Bears; 0H Rescue; 0B Island; libs Island*6",
            "atk 1->1; t 1; play 2 t=1 pay=3 prio; settle_stack",
            "zone 1=H0; stack=0",
        ),
        (
            "two Vehicles produce one Pilot that can crew alone",
            &[PROTOTYPE, FERRY],
            "0B Prodigy's Prototype; 0B Skybox Ferry; 0B Grizzly Bears*2; libs Island*6",
            "act 0; pickc 2; settle; act 1; pickc 3; settle; atk 0->1,1->2; req; recover; settle; act 1; pickc T0; settle",
            "tok 0=1; tap T0=y; pt T0=1/1",
        ),
        (
            "Mavren counts nontoken Vampires, Tajic needs two other declared attackers",
            &[
                record!("1b94a11b-21b0-4465-a520-69608f022fb4"),
                record!("8951d797-6356-4f27-a6de-e013216274d6"),
            ],
            "0B Mavren Fein, Dusk Apostle; 0B Grizzly Bears; 0B Tajic, Blade of the Legion; libs Island*6",
            "atk 0->1,2->1; settle; chk tok 0=1; chk pt 2=2/2; to_main 1; to_main 0; atk T0->1,1->2,2->1; settle_stack",
            "tok 0=1; has_kw T0=lifelink; pt 2=7/7",
        ),
        (
            "opposing Equipment added in response counts its host once, unlike Auras",
            &[CLOUD, THEFT, MANTLE, BEQUEATHAL],
            "0B Cloud, Ex-SOLDIER; 0B Grizzly Bears; 1B Paradise Mantle*2; 0H Magnetic Theft*2; 0H Bequeathal; 0B Forest; 0B Mountain*2; libs Island*6",
            "play 6 t=1 pay=7; atk 0->1,1->2; play 4 t=2,0 pay=8 prio; play 5 t=3,0 pay=9 prio; settle_stack",
            "hand 0=1; attach 2=0; attach 3=0; tok 0=0",
        ),
        (
            "zero draws still use the departed source's last power",
            &[CLOUD, RESCUE, MANTLE, BATTLEGROWTH, GROWTH],
            "any; 0H Cloud, Ex-SOLDIER; 0H Giant Growth; 0H Rescue; 0B Forest; 0B Island; 0B Paradise Mantle; 0B Mountain; 0B Forest; 0B Plains*3; 0B Grizzly Bears; 0H Battlegrowth; 0B Forest; libs Island*6",
            "play 0 pay=6..=10 prio; choice; t 5; settle; chk attach 5=0; play 1 t=0 pay=3; play 12 t=11 pay=13; atk 0->2,11->1; play 2 t=0 pay=4 prio; settle_stack",
            "zone 0=H0; hand 0=1; tok 0:Treasure Token=2",
        ),
        (
            "Barret and Jor count nonattackers for different defenders, then Jor checks his new power",
            &[BARRET, JOR, MANTLE],
            "0B Barret Wallace; 0B Grizzly Bears*2; 0B Paradise Mantle*2; 0B Island*2; 0B Jor Kadeen, First Goldwarden; libs Island*6",
            "use 3 t=1 pay=5; use 4 t=2 pay=6; atk 0->2,7->1; order 0,1; settle",
            "life 1=40; life 2=38; pt 7=4/4; hand 0=1",
        ),
    ]);
}

/// CR 506.2, 508.1b, 508.4: "attacking you" / "attacking one of your opponents" read the attacked
/// player; a creature attacking a planeswalker attacks no player, and entrants count.
#[test]
fn attacking_whom() {
    const ARACHNOGENESIS: &str = record!("b655bee5-52d3-467e-b16c-cfc2edf2b1a1");
    const SURFER: &str = record!("22640b75-8db6-4264-a4aa-9174c159a228");
    const IMPETUS: &str = record!("c8decfdf-1421-4649-acde-5215e7f08bb9");
    let to = |n| Candidate::Player {
        player: PlayerId(n),
    };
    // Seat 1 counts Surfer, a Bears and the Boar entering attacking it; not the Bears on its Jace
    // nor the Boars attacking seats 2 and 3.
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
    exec(&mut g, "settle_stack; pass; play 4 pay=5,6,7 check");
    check(&g, "tok 1:Spider Token=3");

    // The enchanted Bears is not "other"; the one attacking Jace attacks no opponent.
    let mut g = setup(
        &[IMPETUS, JACE],
        "0H Martial Impetus; 0B Plains*3; 0B Grizzly Bears*3; 1B Jace Beleren; libs Island*6",
    );
    exec(&mut g, "play 0 t=4 pay=1,2,3 check");
    let [b0, b1, b2, jace] = [4, 5, 6, 7].map(|i| g.obj(i));
    declare(
        &mut g,
        &[
            (b0, to(1)),
            (b1, to(2)),
            (b2, Candidate::Object { object: jace }),
        ],
    );
    exec(&mut g, "settle_stack");
    check(&g, "pt 4=3/3; pt 5=3/3; pt 6=2/2");

    // Dreadhorde Butcher: combat damage to Jace or to its controller each trigger.
    for (i, life) in [(0, 40), (1, 39)] {
        let mut g = setup(
            &[BUTCHER, JACE],
            "step=BeginCombat; 0B Dreadhorde Butcher; 1B Jace Beleren; libs Island*6",
        );
        let (butcher, jace) = (g.obj(0), g.obj(1));
        let whom = [Candidate::Object { object: jace }, to(1)];
        declare(&mut g, &[(butcher, whom[i].clone())]);
        exec(&mut g, "to Main2");
        check(&g, &format!("ctr 0:+1=1; life 1={life}"));
    }
}

/// CR 506.4c, 608.2b: the attack continues when its destination leaves.
#[test]
fn attacking_targets() {
    const SNARE: &str = record!(witness_only "52bd4331-67b6-4eb8-9566-e00359889fc6");
    const FORT: &str = record!(witness_only "7709ed84-ed71-4dd2-b002-b257418dd79e");
    let mut g = setup(
        &[SNARE, FORT, JACE, RESCUE],
        "step=BeginCombat; 0B Grizzly Bears*4; 0B Storm Crow; 1B Jace Beleren; 2B Jace Beleren; \
         1B Snow Fortress; 1B Soul Snare; 1H Rescue; 1B Island; 1B Plains*4; libs Island*6",
    );
    let to = |player| Candidate::Player {
        player: PlayerId(player),
    };
    let walker = |i| Candidate::Object { object: g.obj(i) };
    let attacks = [to(1), walker(5), to(2), walker(6), to(1)];
    let attacks = [0, 1, 2, 3, 4].map(|i| (g.obj(i), attacks[i as usize].clone()));
    declare(&mut g, &attacks);
    exec(
        &mut g,
        "pass; act 7.2; chk offer_objs=0; t 0; pay 11,12,13; settle_stack; pass; \
        act 8; chk offer_objs=0,1,4; req; chk prompt 1=Choose a target; t 1; pay 14; \
        play 9 t=5 pay=10 prio; pass 4; req; chk zone 5=H1; chk stack=1; recover; settle",
    );
    check(&g, "dmg 0=1; zone 1=B; stack=0");
    assert!(g.state.rules.combat.iter().any(|a| a.attacker == g.obj(1)));

    // CR 506.4: type loss removes the destination even while Jace stays in play.
    const MOON: &str = record!("339a7418-9a29-4eae-a3c2-ea590d175936");
    const LEYLINE: &str = record!("9dc65ffe-17fc-4280-b4bd-78073ac7e12b");
    let mut g = setup(
        &[SNARE, JACE, MOON, LEYLINE],
        "step=BeginCombat; 0B Grizzly Bears*2; 1B Jace Beleren; 1B Soul Snare; 1B Plains; \
         0B Leyline of Anticipation; 0H Imprisoned in the Moon; 0B Island*3; libs Island*6",
    );
    let [bear, other, jace] = [0, 1, 2].map(|i| g.obj(i));
    declare(
        &mut g,
        &[(bear, Candidate::Object { object: jace }), (other, to(1))],
    );
    exec(
        &mut g,
        "play 6 t=2 pay=7,8,9; pass; act 3; chk offer_objs=1; t 1; pay 4; settle",
    );
    check(&g, "has_type 2=Land; zone 0=B; zone 1=E");
}

/// CR 118.12a, 508.5, 603.4, 608.2h: the defender is recorded, the deciding controller is measured.
#[test]
fn event_controller_decides() {
    const KAZUUL: &str = record!(witness_only "f8bf3d91-cb50-48ce-88c6-cdcb37b64b57");
    const EDRIC: &str = record!(witness_only "9a1de7e4-9930-4db3-a8f3-d146d0abf38b");
    use mtg_witness::run;
    let attack = "0B Grizzly Bears; 1B Kazuul, Tyrant of the Cliffs; 0B Forest*3; 1B Jace Beleren";
    let mut g = setup(&[KAZUUL, JACE], attack);
    exec(
        &mut g,
        "atk 0->1; to_choice; chk reason=0:OptionalEffect; recover; chk prompt 0=Pay for Grizzly Bears?",
    );
    assert_eq!(
        g.observe_seat(0).decision_context.unwrap().about,
        Some(g.handle_for(PlayerId(0), g.obj(0)).unwrap())
    );
    let seats = g.capture_table_events(|g| exec(g, "flag n; settle_stack"));
    assert!(seats.iter().all(|events| events.iter().any(|e| matches!(
        e,
        VisibleTableEvent::OptionalAnswered {
            player: PlayerId(0),
            accepted: false,
            ..
        }
    ))));
    check(&g, "tok 1:Ogre Token=1; pt T0=3/3");
    for (script, result) in [
        (
            "to Attackers; pickc 5; to_choice; flag n; settle_stack",
            "tok 1:Ogre Token=1",
        ),
        (
            "atk 0->1; to_choice; flag y; pay 2..=4; settle_stack",
            "tok 1=0; tap 4=y",
        ),
        ("atk 0->2; req", "stack=0"),
    ] {
        run(&[KAZUUL, JACE], attack, script, result);
    }
    run(
        &[KAZUUL, crate::token_controllers::ACT_OF_AGGRESSION],
        "any; 0B Grizzly Bears; 1B Kazuul, Tyrant of the Cliffs; 2H Act of Aggression; 2B Mountain*8",
        "atk 0->1; pass 2; cast 2; hyb R,R; t 0; pay 3..=7; to_choice; chk reason=2:OptionalEffect; flag y; restore; pay 8..=10; settle_stack",
        "tok 1=0; ctrl 0=2; tap 10=y",
    );
    // After damage seat 3 can steal the dealer before it dies. Its
    // owner and event-time controller are both still seat 0.
    for (response, seat) in [
        ("", 0),
        (
            "to CombatDamage; pass 3; cast 6; hyb R,R; t 0; pay 7..=11; pass 4; req; chk ctrl 0=3; play 2 t=0 pay=3..=5 prio;",
            3,
        ),
    ] {
        let mut g = setup(
            &[EDRIC, crate::token_controllers::ACT_OF_AGGRESSION],
            "any; 0B Grizzly Bears; 1B Edric, Spymaster of Trest; 0H Murder; 0B Swamp*3; 3H Act of Aggression; 3B Mountain*5; libs Island*5",
        );
        exec(
            &mut g,
            &format!("atk 0->2; {response} to_choice; chk reason={seat}:OptionalEffect; recover"),
        );
        let about = g.observe_seat(seat).decision_context.unwrap().about;
        assert_eq!(
            about,
            (seat == 0).then(|| g.handle_for(PlayerId(seat), g.obj(0)).unwrap())
        );
        exec(&mut g, "flag y; settle_stack");
        check(
            &g,
            if seat == 0 {
                "hand 0=2"
            } else {
                "zone 0=G0; hand 3=1"
            },
        );
    }
}
