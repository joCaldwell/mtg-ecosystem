//! CR 400.7, 602.5, 606.2, 701.35a, 800.4m: detain combat + activation prohibitions, control change, controller departure, planeswalkers.
use mtg_contracts::kir::{ActivationBan, CombatProhibitionScope, CombatRequirement, Until};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 4] = [
    record!("3f2a27a1-f9cf-4dac-a248-5c6af4de3722"), // Azorius Arrester
    record!("191ec087-7817-4c56-b2d5-66de5c663536"), // Lyev Skyknight
    record!("9d08af23-9f4a-4097-9abc-3b17475ab744"), // Act of Treason
    record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba"), // Jace Beleren
];

fn assert_detained(g: &Game, want: &[ObjectId]) {
    let (mut combat, mut banned) = (vec![], vec![]);
    for e in &g.state.rules.effects {
        match &e.kind {
            ResolvedEffectKind::CombatProhibition {
                affects: CombatProhibitionScope::Target { target },
                restriction: CombatRequirement::CantAttackOrBlock,
            } => {
                assert_eq!(e.duration.until, Until::ControllerNextTurn);
                combat.push(*target);
            }
            ResolvedEffectKind::ActivationProhibition {
                target,
                abilities: ActivationBan::All,
            } => {
                assert_eq!(e.duration.until, Until::ControllerNextTurn);
                banned.push(*target);
            }
            _ => {}
        }
    }
    assert_eq!((combat, banned), (want.to_vec(), want.to_vec()));
}

fn published(g: &Game, seat: u8, name: &str) -> (Vec<Option<VisibleActivationBan>>, usize) {
    let o = g.observe_seat(seat);
    let objs: Vec<_> = o
        .view
        .objects
        .iter()
        .filter(|x| {
            x.zone == Zone::Battlefield
                && x.names
                    .as_ref()
                    .is_some_and(|n| n.iter().any(|s| s == name))
        })
        .collect();
    let effs = o
        .view
        .effects
        .iter()
        .filter(|e| {
            e.kind == VisibleEffectKind::Other
                && matches!(e.duration, VisibleDuration::UntilTurnOf { .. })
                && e.text.to_ascii_lowercase().contains("activated abilities")
                && objs.iter().any(|x| e.cards.contains(&x.handle))
        })
        .count();
    (objs.iter().map(|x| x.activation_ban).collect(), effs)
}

fn check_attackers(g: &mut Game, seat: u8, banned: ObjectId, free: ObjectId) {
    assert_eq!(g.state.rules.active, Some(PlayerId(seat)));
    exec(g, "to Attackers");
    let d = g.req();
    assert_eq!(d.reason, Reason::Attackers);
    g.checked_recoverable();
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("pick")
    };
    let may = |o| {
        d.index(&Candidate::Object { object: o })
            .is_some_and(|i| slots.iter().any(|s| s.subject == Some(i)))
    };
    assert!(!may(banned) && may(free));
    g.reply(&d, d.attack(vec![]));
}

#[test]
fn detain_follows_control_changes_survives_departure_and_stops_planeswalkers() {
    let p0_act = ActivatedAbilityIdentity::Printed { index: 0 };

    // Azorius Arrester + Act of Treason: persists under new controller & seats 1-3, expires on seat 0's next turn.
    let mut g = setup(
        &CARDS,
        "seed=35; unstarted; 0H Azorius Arrester; 0H Act of Treason; 0B Plains*2; 0B Mountain*3; 0B Grizzly Bears; 1B Seeker of Skybreak; 1B Llanowar Elves; libs Island*8",
    );
    let [bears, seeker, elves] = [7, 8, 9].map(|i| g.obj(i));
    exec(&mut g, "cast 0; pay 2..=3; choice; t 8; settle");
    assert_detained(&g, &[seeker]);
    for seat in [0, 1] {
        assert_eq!(
            published(&g, seat, "Seeker of Skybreak"),
            (vec![Some(VisibleActivationBan::All)], 1)
        );
        assert_eq!(published(&g, seat, "Llanowar Elves"), (vec![None], 0));
    }
    exec(
        &mut g,
        "play 1 t=8 pay=4..=6 check; chk ctrl 8=0; chk can_act 8=n",
    );
    assert_detained(&g, &[seeker]);
    assert!(g.validate_activation(PlayerId(0), seeker, p0_act).is_err());
    check_attackers(&mut g, 0, seeker, bears);
    exec(
        &mut g,
        "to_main 1; recover; chk ctrl 8=1; chk can_act 8=n; chk can_mana 9=y",
    );
    assert!(g.validate_activation(PlayerId(1), seeker, p0_act).is_err());
    check_attackers(&mut g, 1, seeker, elves);
    for step in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, step);
        g.checked_recoverable();
        assert_detained(&g, &[seeker]);
    }
    exec(&mut g, "to_turn 0; recover");
    assert_detained(&g, &[]);
    assert!(
        published(&g, 1, "Seeker of Skybreak") == (vec![None], 0)
            && g.validate_activation(PlayerId(1), seeker, p0_act).is_ok()
    );

    // CR 800.4m: detaining player concedes -> lasts through seats 1-3, ends where seat 0's turn would begin.
    let mut g = setup(
        &CARDS,
        "seed=35; unstarted; 0H Azorius Arrester; 0B Plains*2; 1B Seeker of Skybreak; 1B Grizzly Bears; libs Island*8",
    );
    let [seeker, bears] = [3, 4].map(|i| g.obj(i));
    exec(&mut g, "cast 0; pay 1..=2; choice; t 3; settle");
    assert_detained(&g, &[seeker]);
    exec(&mut g, "to_main 1; recover; concede 0; recover");
    assert_detained(&g, &[seeker]);
    check_attackers(&mut g, 1, seeker, bears);
    check(&g, "live 0=n");
    for step in ["to End", "to_turn 2; to End", "to_turn 3; to End"] {
        exec(&mut g, step);
        g.checked_recoverable();
        assert_detained(&g, &[seeker]);
    }
    exec(&mut g, "to_main 1; recover");
    assert_detained(&g, &[]);
    assert!(g.validate_activation(PlayerId(1), seeker, p0_act).is_ok());

    // Lyev Skyknight detaining Jace Beleren: no loyalty ability offered or accepted.
    let mut g = setup(
        &CARDS,
        "seed=35; unstarted; 0H Lyev Skyknight; 0B Plains; 0B Island*2; 1B Jace Beleren; libs Island*8",
    );
    let jace = g.obj(4);
    exec(&mut g, "cast 0; pay 1..=3; choice; t 4; settle");
    assert_detained(&g, &[jace]);
    exec(
        &mut g,
        "to_main 1; recover; chk can_act 4.0=n; chk can_act 4.1=n; chk can_act 4.2=n",
    );
    assert!(g.validate_activation(PlayerId(1), jace, p0_act).is_err());
    exec(&mut g, "to_main 0; recover");
    assert_detained(&g, &[]);
}
