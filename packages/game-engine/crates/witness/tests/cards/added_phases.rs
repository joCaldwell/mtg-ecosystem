//! CR 500.8, 501.1, 505.1a–b, 603.7b, 614.10: added beginning, combat and main phases, second-main triggers, end-of-combat sacrifice, and skipped draw steps.
use mtg_contracts::kir::TurnPart;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 11] = [
    record!("20129459-a386-41eb-899d-1aede3427300"), // Aggravated Assault
    record!("d4f28a4b-d821-4132-bdec-4c528318f8e2"), // Hellkite Charger
    record!("28eb696f-a42c-4444-8139-dfd62029e020"), // Cautious Survivor
    record!("b7f72e54-7e3a-4720-be69-fc8c5eb4c190"), // Crumbling Colossus
    record!("eb7ae3e8-0489-4f3a-8343-7e7ec2fe3f01"), // Damia, Sage of Stone
    record!("037355be-71e7-4866-80a6-80352c304970"), // Karlach, Fury of Avernus
    record!("516101be-be39-4d84-8fee-d8a79930dd0a"), // Sphinx of the Second Sun
    record!("91520db8-2d50-4c17-9f0e-2f92f63285f7"), // Avizoa
    record!("6f8bf968-0571-4582-8c04-9791e44d5df0"), // Nyx Weaver
    record!("2d30a634-43c6-4e78-ba10-7ef7ee17ac40"), // Carrier Pigeons
    record!("504d5c29-7c37-4c31-8549-2a49eeef74c8"), // Reality Ripple
];

fn phases(g: &Game) -> Vec<(Phase, bool)> {
    g.state
        .rules
        .turn
        .schedule
        .begun
        .iter()
        .map(|e| (e.phase, e.added))
        .collect()
}

fn play(g: &mut Game, atks: &[u32], pays: &mut Vec<bool>, stop: impl Fn(&Game) -> bool) {
    let mut seen = g.state.rules.turn.clone();
    for _ in 0..400 {
        let d = Driver::request(g, 1);
        if g.state.rules.turn != seen {
            seen = g.state.rules.turn.clone();
            assert_restorable(g);
            assert_recoverable_pending(g);
        }
        if d.reason == Reason::Priority
            && d.player == PlayerId(0)
            && g.state.rules.stack.is_empty()
            && stop(g)
        {
            return;
        }
        let ans = match &d.reason {
            Reason::Attackers => d.attack(
                atks.iter()
                    .map(|i| g.obj(*i))
                    .filter(|o| {
                        g.zone(*o) == Some(Zone::Battlefield)
                            && !g.state.rules.objects[&o.card].tapped
                    })
                    .map(|o| (o, PlayerId(1)))
                    .collect(),
            ),
            Reason::OptionalEffect => d
                .pick_one(&Candidate::Flag {
                    flag: if pays.is_empty() || !pays.remove(0) {
                        Flag::Decline
                    } else {
                        Flag::Accept
                    },
                })
                .unwrap(),
            Reason::OrderTriggers => Answer::Order {
                order: (0..d.candidates.len() as u32).collect(),
            },
            Reason::Mana { .. } => {
                g.finish_pay().to_priority();
                continue;
            }
            _ => default_answer(&d),
        };
        g.reply(&d, ans);
    }
    panic!("never reached stop");
}

#[test]
fn added_phases_are_whole_phases() {
    use Phase::{
        Beginning as B, Combat as C, Ending as E, PostcombatMain as M, PrecombatMain as PM,
    };
    let second_main = |g: &Game| {
        g.turn().step == TurnStep::PostcombatMain
            && g.state.rules.turn.schedule.main_phases() == 2
            && g.life(0) == 42.into()
    };

    // Precombat Aggravated Assault twice: added main is 2nd main (land play allowed, Cautious Survivor triggers once).
    let mut g = setup(
        &CARDS,
        "0B Aggravated Assault; 0B Cautious Survivor; 0B Mountain*10; 0H Mountain; libs Island*8",
    );
    exec(&mut g, "use 0");
    play(&mut g, &[1], &mut vec![], second_main);
    exec(&mut g, "land 12; req; use 0");
    play(&mut g, &[1], &mut vec![], |g| {
        g.turn().step == TurnStep::End
    });
    assert_eq!(
        phases(&g),
        [
            (B, false),
            (PM, false),
            (C, true),
            (M, true),
            (C, true),
            (M, true),
            (C, false),
            (M, false),
            (E, false)
        ]
    );
    assert!(g.life(0) == 42.into() && g.life(1) < 40.into());

    // Postcombat Aggravated Assault: added main is 3rd main (Cautious Survivor does not trigger again).
    let mut g = setup(
        &CARDS,
        "0B Aggravated Assault; 0B Cautious Survivor; 0B Mountain*5; libs Island*8",
    );
    play(&mut g, &[1], &mut vec![], second_main);
    exec(&mut g, "use 0");
    play(&mut g, &[1], &mut vec![], |g| {
        g.turn().step == TurnStep::End
    });
    assert!(
        phases(&g)
            == [
                (B, false),
                (PM, false),
                (C, false),
                (M, false),
                (C, true),
                (M, true),
                (E, false)
            ]
            && g.life(0) == 42.into()
    );

    // Hellkite Charger + Crumbling Colossus: paid adds combat (Colossus sacrificed at first end-of-combat -> 23 vs 28 life).
    for paid in [true, false] {
        let mut g = setup(
            &CARDS,
            "0B Hellkite Charger; 0B Crumbling Colossus; 0B Mountain*7; libs Island*8",
        );
        play(&mut g, &[0, 1], &mut vec![paid], |g| {
            g.turn().step == TurnStep::End
        });
        let mut want = vec![(B, false), (PM, false), (C, false)];
        if paid {
            want.push((C, true));
        }
        want.extend([(M, false), (E, false)]);
        assert_eq!(phases(&g), want);
        check(&g, if paid { "life 1=23" } else { "life 1=28" });
    }

    // CR 603.4: Karlach asks for the first combat phase, so the added one adds no third.
    let mut g = setup(&CARDS, "0B Karlach, Fury of Avernus; libs Island*8");
    play(&mut g, &[0], &mut vec![], |g| {
        g.turn().step == TurnStep::End
    });
    let once = [(C, false), (C, true), (M, false), (E, false)];
    assert_eq!(phases(&g)[2..], once);
    check(&g, "life 1=30");

    // CR 500.11, 614.10: Damia's upkeep refills the hand, then no draw step adds an eighth card.
    let mut g = setup(&CARDS, "0B Damia, Sage of Stone; libs Island*12");
    for run in ["to_turn 0", "to_main 0; chk hand 0=7"] {
        exec(&mut g, run);
        assert_eq!(g.observe_seat(1).view.turn.without, [TurnPart::Draw]);
    }
}

/// CR 501.1, 502.1–3, 602.5b, 603.7b, 614.10: an added beginning phase has all
/// its steps, a skip of the next untap step takes its one, and the turn is
/// still the same.
#[test]
fn an_added_beginning_phase_untaps_and_draws_again_in_the_same_turn() {
    for skip in [false, true] {
        let mut g = setup(
            &CARDS,
            "0B Sphinx of the Second Sun; 0B Avizoa; 0B Nyx Weaver; 0B Plains; 0B Island*5; 0H Carrier Pigeons; 0H Reality Ripple; 0H Mountain; libs Island*20",
        );
        exec(&mut g, "play 9 check; play 10 t=3 check; land 11");
        if skip {
            exec(&mut g, "use 1; settle");
            let skips = g.observe_seat(1).view.turn.skips;
            assert_eq!(
                skips.iter().map(|s| s.what).collect::<Vec<_>>(),
                [TurnPart::Untap]
            );
        }
        exec(&mut g, "to PostcombatMain; settle; chk hand 0=0; to Upkeep");
        assert_eq!(g.state.rules.turn.lands_played, 1);
        // The turn's own untap step did happen.
        let turn = g.observe_seat(1).view.turn;
        assert_eq!((turn.skips, turn.without), (vec![], vec![]));
        let (yes, no) = if skip { ("n", "y") } else { ("y", "n") };
        exec(
            &mut g,
            &format!("restore; chk turn=1; chk phased 3={no}; chk tap 4={no}; chk can_act 1={yes}"),
        );
        // Nyx Weaver triggers again; Carrier Pigeons waits for the next turn.
        exec(&mut g, "chk stack=1; settle; chk gy 0=3; to Draw; restore");
        exec(&mut g, "chk hand 0=1; to End; to Upkeep; chk turn=2");
        exec(&mut g, "settle; chk hand 0=2; to_turn 0");
        check(&g, "phased 3=n; tap 4=n");
    }
}
