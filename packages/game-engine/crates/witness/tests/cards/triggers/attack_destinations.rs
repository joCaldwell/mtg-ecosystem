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
const JEWEL: &str = record!("98492d7d-3b9e-4ae1-ac45-1b508d6d2670");

fn declare(g: &mut Game, attacks: &[(ObjectId, Candidate<Rules>)]) {
    let d = g.pass_until(|_, d| d.reason == Reason::Attackers);
    g.reply(&d, d.assign(attacks.iter().cloned()));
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

    // CR 509.1h, 603.2c: attacks on you that aren't blocked are one event; one
    // on your planeswalker is none of them, and one on another player isn't yours.
    for (at_you, ctrl, hand) in [(true, 0, 3), (false, 1, 0)] {
        let mut g = setup(
            &[JEWEL, JACE],
            "step=BeginCombat; 1B Coveted Jewel; 1B Jace Beleren; 0B Grizzly Bears*4; 1B Grizzly Bears; libs Island*9",
        );
        let [jace, b0, b1, b2, b3] = [1, 2, 3, 4, 5].map(|i| g.obj(i));
        let open = if at_you { to(1) } else { to(2) };
        declare(
            &mut g,
            &[
                (b0, to(1)),
                (b1, Candidate::Object { object: jace }),
                (b2, open.clone()),
                (b3, open),
            ],
        );
        exec(
            &mut g,
            "pass 1; mana 0; col R; chk tap 0=y; blk 6->2; restore; to Main2",
        );
        exec(
            &mut g,
            &format!(
                "chk ctrl 0={ctrl}; chk hand 0={hand}; chk tap 0={}",
                if at_you { "n" } else { "y" }
            ),
        );
    }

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

/// CR 508.6, 603.4, 608.2h, 506.4: "attacking" follows the combat, "attacked" the declaration.
#[test]
fn declaration_conditions_read_whom_each_creature_attacked() {
    const MANGARA: &str = record!("cbcb6d9a-6ae5-4bcd-8013-2b657553764a");
    const THRESHOLD: &str = record!("c6639b52-b51d-46e7-a83c-c4621b1cecaa");
    const FIREMANE: &str = record!("ac675899-25bb-4f06-9c8c-bf188024495f");
    const BREENA: &str = record!("d11e627b-8a48-411d-a261-2c9a02a758ba");
    const CALLIGRAPHER: &str = record!("ee7ebbc1-2f9e-4867-a522-424869b6d772");
    const VAULT: &str = record!("7acd7ef5-0e26-436d-962a-1a391f81c2e8");
    const RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");

    // Seat 0's Bears attack `at` (seat 1's Jace is `None`), `script` runs over the trigger.
    let combat = |watcher: &str, record, at: [Option<u8>; 2], script: &str| {
        let mut g = setup(
            &[record, JACE, VAULT, RIPPLE],
            &format!(
                "step=BeginCombat; life 2=43; life 3=42; 1B {watcher}; 1B Jace Beleren; 0B Grizzly Bears*2; \
                 0B Perilous Vault; 0H Reality Ripple; 0H Lightning Bolt; 0B Island*5; 0B Mountain; libs Island*6"
            ),
        );
        let [jace, b0, b1] = [1, 2, 3].map(|i| g.obj(i));
        let to = |seat: Option<u8>| match seat {
            Some(n) => Candidate::Player {
                player: PlayerId(n),
            },
            None => Candidate::Object { object: jace },
        };
        declare(&mut g, &[(b0, to(at[0])), (b1, to(at[1]))]);
        exec(&mut g, script);
        g
    };
    let phase_out = "play 5 t=2 pay=7,8 check";
    let mangara = "Mangara, the Diplomat";
    // The attackers and Jace leave together: each still counts by what it was attacking.
    let mut g = combat(
        mangara,
        MANGARA,
        [None, Some(1)],
        "use 4 pay=7,8,9,10,11 prio; pass 4; req; chk zone 1=E; chk zone 2=E; chk stack=1; restore",
    );
    let mut forgotten = g.fork();
    forgotten.state.rules.departed_facts.clear();
    assert!(forgotten.validate_state().is_err());
    exec(&mut g, "settle; chk hand 1=1");
    combat(
        mangara,
        MANGARA,
        [None, Some(1)],
        "req; chk stack=1; concede 0; restore; settle; chk hand 1=1",
    );
    combat(
        mangara,
        MANGARA,
        [None, Some(1)],
        &format!("{phase_out}; settle; chk hand 1=0"),
    );
    combat(
        "Ever-Watching Threshold",
        THRESHOLD,
        [None, Some(2)],
        &format!("{phase_out}; settle; chk hand 1=1"),
    );
    // A creature attacking your planeswalker didn't attack you.
    let firemane = "Firemane Commando";
    combat(
        firemane,
        FIREMANE,
        [None, Some(2)],
        "settle; chk hand 0=3; chk hand 1=0",
    );
    combat(
        firemane,
        FIREMANE,
        [Some(1), Some(2)],
        "settle; chk hand 0=2",
    );
    let breena = "Breena, the Demagogue";
    combat(
        breena,
        BREENA,
        [Some(2), Some(2)],
        "settle; chk hand 0=3; chk ctr 0:+1=2",
    );
    combat(
        breena,
        BREENA,
        [Some(2), Some(2)],
        "play 6 t=p2 pay=12 check; settle; chk hand 0=1; chk ctr 0:+1=0",
    );
    // Each trigger names the opponent its "if" is about (CR 603.4).
    combat(
        breena,
        BREENA,
        [Some(2), Some(3)],
        "choice; order 0,1; req; chk reads 0=defending_player:p3,attacking_player:p0; \
         restore; settle; chk hand 0=4",
    );
    let g = combat(
        "Combat Calligrapher",
        CALLIGRAPHER,
        [Some(2), Some(1)],
        "settle; chk tok 0=1; chk tap T0=y",
    );
    let token = g.state.rules.combat.last().unwrap();
    assert_eq!(token.defender, PlayerId(2));
}

/// CR 510.1c, 704.5g, 704.5i: it takes damage as a blocker only, and dies once.
#[test]
fn an_attacked_planeswalker_blocks() {
    const COATING: &str = record!("f4bdc551-c2eb-4a34-a3e3-b4a017c925af");
    const ENSOUL: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
    const BEHEMOTH: &str = record!("cadf7be1-4a74-4163-bb2f-6bfbbb557973");
    let split = "blk 1->0,6->0; to_choice; dmg_dist 1=3,6=3; settle; chk zone 6=G1";
    let alone = "blk 1->0; to Main2";
    // CR 702.19b: the Bears that attack Jace deal it 2 of its 5 toughness.
    let over = "blk 1->0; to_choice; div 1,1,1,p1,p1,p1; settle; chk life 1=37";
    for (attacker, at_jace, script) in [
        ("Colossal Dreadmaw", 0, split),
        ("Siege Behemoth", 0, alone),
        ("Colossal Dreadmaw", 7, over),
    ] {
        let board = format!(
            "any; 0B {attacker}; 1B Jace Beleren; 0B Liquimetal Coating; 0H Ensoul Artifact; 0B Island*2; 1B Grizzly Bears; 0B Grizzly Bears; libs Forest*6"
        );
        let mut g = setup(&[JACE, COATING, ENSOUL, BEHEMOTH], &board);
        exec(&mut g, "use 2 t=1 check; play 3 t=1 pay=4,5 check");
        let mut attacks = vec![(g.obj(at_jace), Candidate::Object { object: g.obj(1) })];
        if at_jace != 0 {
            let player = PlayerId(1);
            attacks.push((g.obj(0), Candidate::Player { player }));
        }
        declare(&mut g, &attacks);
        exec(&mut g, &format!("{script}; chk zone 1=G1; recover"));
    }
}
