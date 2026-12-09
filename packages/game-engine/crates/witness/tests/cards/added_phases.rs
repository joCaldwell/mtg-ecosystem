//! CR 500.8: effects that add combat and main phases. An added main phase
//! is a postcombat main phase (CR 505.1a); "your second main phase" is the
//! turn's second main phase only (CR 505.1b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 4] = [
    record!("20129459-a386-41eb-899d-1aede3427300"), // Aggravated Assault
    record!("d4f28a4b-d821-4132-bdec-4c528318f8e2"), // Hellkite Charger
    record!("28eb696f-a42c-4444-8139-dfd62029e020"), // Cautious Survivor
    record!("b7f72e54-7e3a-4720-be69-fc8c5eb4c190"), // Crumbling Colossus
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

/// The kinds of this turn's phases so far, `true` for an added one.
fn phases(g: &Game) -> Vec<(Phase, bool)> {
    let schedule = &g.state.rules.turn.schedule;
    schedule
        .begun
        .iter()
        .map(|entry| (entry.phase, entry.added))
        .collect()
}

/// Play the turn until `stop` holds at seat 0's priority with an empty
/// stack. Seat 0 attacks seat 1 with each untapped board id in `attackers`
/// and answers each "you may pay" with the next of `pays` (then no).
/// Every phase's first step leaves a restorable, recoverable game.
fn play(g: &mut Game, attackers: &[u32], pays: &mut Vec<bool>, stop: impl Fn(&Game) -> bool) {
    let mut seen = g.state.rules.turn.position();
    for _ in 0..400 {
        let d = Driver::request(g, 1);
        if g.state.rules.turn.position() != seen {
            seen = g.state.rules.turn.position();
            assert_restorable(g);
            assert_recoverable_pending(g);
        }
        if d.reason == Reason::Priority
            && d.player == P0
            && g.state.rules.stack.is_empty()
            && stop(g)
        {
            return;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(
                attackers
                    .iter()
                    .map(|id| g.obj(*id))
                    .filter(|object| {
                        g.zone(*object) == Some(Zone::Battlefield)
                            && !g.state.rules.objects[&object.card].tapped
                    })
                    .map(|object| (object, P1))
                    .collect(),
            ),
            Reason::OptionalEffect => {
                let flag = if pays.is_empty() || !pays.remove(0) {
                    Flag::Decline
                } else {
                    Flag::Accept
                };
                d.pick_one(&Candidate::Flag { flag }).unwrap()
            }
            Reason::OrderTriggers => Answer::Order {
                order: (0..u32::try_from(d.candidates.len()).unwrap()).collect(),
            },
            Reason::Mana { .. } => {
                g.finish_pay().to_priority();
                continue;
            }
            _ => default_answer(&d),
        };
        g.reply(&d, answer);
    }
    panic!("the turn never reached the stop");
}

fn at(step: TurnStep, mains: usize) -> impl Fn(&Game) -> bool {
    move |g| g.state.rules.turn.step == step && g.state.rules.turn.schedule.main_phases() == mains
}

/// Aggravated Assault: "Untap all creatures you control. After this main
/// phase, there is an additional combat phase followed by an additional
/// main phase." Cautious Survivor gains 2 life at the beginning of your
/// second main phase if it's tapped. Hellkite Charger: "you may pay
/// {5}{R}{R}. If you do, untap all attacking creatures and after this
/// phase, there is an additional combat phase."
#[test]
fn added_phases_are_whole_phases() {
    use Phase::{
        Beginning as B, Combat as C, Ending as E, PostcombatMain as M, PrecombatMain as PM,
    };

    // Assault in the precombat main: its added main is the second main, a
    // main phase for land plays; again there, another combat and main come
    // before the turn's own combat, which still comes. The Survivor attacks
    // in each added combat and is tapped in every later main phase.
    let mut g = setup(
        &CARDS,
        "0B Aggravated Assault; 0B Cautious Survivor; 0B Mountain*10; 0H Mountain; libs Island*8",
    );
    let (start, foe) = (g.life(P0.0), g.life(P1.0));
    exec(&mut g, "use 0");
    play(&mut g, &[1], &mut vec![], |g| {
        at(TurnStep::PostcombatMain, 2)(g) && g.life(P0.0) == plus(&start, 2)
    });
    exec(&mut g, "land 12; req");
    assert_eq!(g.state.rules.turn.lands_played, 1);
    exec(&mut g, "use 0");
    play(&mut g, &[1], &mut vec![], |g| {
        g.state.rules.turn.step == TurnStep::End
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
    assert_eq!(g.life(P0.0), plus(&start, 2));
    assert!(g.life(P1.0) < foe);

    // Assault in the postcombat main: that main was the second; its added
    // main is the third and gains nothing.
    let mut g = setup(
        &CARDS,
        "0B Aggravated Assault; 0B Cautious Survivor; 0B Mountain*5; libs Island*8",
    );
    let start = g.life(P0.0);
    play(&mut g, &[1], &mut vec![], |g| {
        at(TurnStep::PostcombatMain, 2)(g) && g.life(P0.0) == plus(&start, 2)
    });
    exec(&mut g, "use 0");
    play(&mut g, &[1], &mut vec![], |g| {
        g.state.rules.turn.step == TurnStep::End
    });
    assert_eq!(
        phases(&g),
        [
            (B, false),
            (PM, false),
            (C, false),
            (M, false),
            (C, true),
            (M, true),
            (E, false)
        ]
    );
    assert_eq!(g.life(P0.0), plus(&start, 2));

    // Hellkite Charger: paid, it untaps and attacks again in an added
    // combat; unpaid, the turn has one combat. Crumbling Colossus's delayed
    // "sacrifice it at end of combat", made in the first combat, fires once
    // at that combat's end (CR 603.7b), so it misses the added combat; the
    // driver restores and recovers at every position in between.
    for paid in [true, false] {
        let mut g = setup(
            &CARDS,
            "0B Hellkite Charger; 0B Crumbling Colossus; 0B Mountain*7; libs Island*8",
        );
        play(&mut g, &[0, 1], &mut vec![paid], |g| {
            g.state.rules.turn.step == TurnStep::End
        });
        let combats = if paid {
            vec![(C, false), (C, true)]
        } else {
            vec![(C, false)]
        };
        let mut expected = vec![(B, false), (PM, false)];
        expected.extend(combats);
        expected.extend([(M, false), (E, false)]);
        assert_eq!(phases(&g), expected, "paid {paid}");
        check(&g, if paid { "life 1=23" } else { "life 1=28" });
    }
}
