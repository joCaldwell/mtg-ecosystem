//! CR 701.10a-c: doubling a creature's power or toughness gives it +X/+0
//! or +0/+X, where X is that creature's own value as the effect begins,
//! sign kept (CR 107.1b). One effect captures the whole set (CR 611.2c)
//! with one delta per member, all read before any member changes; a later
//! change to the creature leaves its delta as it was. Each board is checked
//! for state validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "At the beginning of each combat, double the power and toughness of
/// each creature you control until end of turn."
const UNNATURAL_GROWTH: &str = record!("7324abaa-48da-439d-9339-b0ea5eea612e");
/// "Double the power of target creature until end of turn."
const UNLEASH_FURY: &str = record!("4eaa100c-f1ef-4a2b-9370-5dad7f3a95f2");
/// "Choose one — • Two-Weapon Fighting — Double target creature's power
/// and toughness until end of turn. • Archery — ..."
const CHOOSE_YOUR_WEAPON: &str = record!("a3acb58d-3fb1-4602-8575-d78b716b0ea5");
/// "Defender" (0/3).
const WALL_OF_WOOD: &str = record!("aa5e6894-8c97-46f8-a0fd-07c6db51e9a7");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen doubling witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// Seat 0's main phase with `cards` (name, in hand) in order, so card `i`
/// is `CardId(i)`.
fn game(records: &[&str], cards: &[(&str, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog
        .definitions
        .extend(records.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut b = Board::new(catalog, "cap74-doubled-pt").step(TurnStep::PrecombatMain);
    for (name, in_hand) in cards {
        b = b.permanent_or_hand(name, 0, 0, *in_hand);
    }
    Game::with_trace(
        b.libraries("Island", 8).seed([74; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
    // Every seat pairs each member with its own delta, whatever order its
    // handles put the members in.
    let mut held = vec![];
    for e in g.state.rules.effects.iter() {
        if let ResolvedEffectKind::Continuous {
            targets, changes, ..
        } = &e.kind
        {
            for change in changes {
                if let ResolvedChange::PowerToughness { deltas } = change {
                    held.extend(targets.iter().copied().zip(deltas.iter().cloned()));
                }
            }
        }
    }
    held.sort_by_key(|(object, _)| *object);
    for seat in 0..4 {
        let mut shown = vec![];
        for e in g.visible_effects(PlayerId(seat)).unwrap() {
            if let VisibleEffect::Continuous {
                targets, changes, ..
            } = e
            {
                for change in changes {
                    if let ResolvedChange::PowerToughness { deltas } = change {
                        shown.extend(targets.iter().zip(deltas).map(|(target, delta)| {
                            let handle = target.current.as_ref().unwrap();
                            (g.resolve_handle(PlayerId(seat), handle).unwrap(), delta)
                        }));
                    }
                }
            }
        }
        shown.sort_by_key(|(object, _)| *object);
        assert_eq!(shown, held, "seat {seat}");
    }
}

/// Pass priority until the stack is empty.
fn resolve(g: &mut Game) {
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty() && d.reason == Reason::Priority {
            break;
        }
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        Driver::pass(g);
    }
    assert!(g.state.rules.stack.is_empty());
}

fn pt(g: &Game, card: u32) -> (Quantity, Quantity) {
    let c = g.characteristics(Driver::object(g, card)).unwrap();
    (c.power.unwrap(), c.toughness.unwrap())
}

/// One step of a row.
#[derive(Clone, Copy)]
enum Step {
    /// Cast hand card `spell` (choosing `mode` first) at `target`, paying
    /// with `lands`, and let it resolve.
    Cast {
        spell: u32,
        mode: Option<u8>,
        target: u32,
        lands: &'static [u32],
    },
    /// Pass into the beginning of combat and resolve what triggers there.
    Combat,
}

fn perform(g: &mut Game, step: Step) {
    match step {
        Step::Cast {
            spell,
            mode,
            target,
            lands,
        } => {
            Driver::cast(g, CardId(spell));
            let mut d = Driver::request(g, u64::MAX);
            if let Some(mask) = mode {
                let modes = d
                    .candidates
                    .iter()
                    .find(|c| matches!(c, Candidate::Modes { mask: m, .. } if *m == mask))
                    .unwrap();
                let pick = d.index(modes).unwrap();
                g.respond(
                    d.player,
                    d.id,
                    Answer::Pick {
                        picks: vec![vec![pick]],
                    },
                )
                .unwrap();
                d = Driver::request(g, u64::MAX);
            }
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            let answer = d.targets(vec![Driver::object(g, target)]);
            g.respond(d.player, d.id, answer).unwrap();
            Driver::pay(g, lands);
        }
        Step::Combat => {
            while g.state.rules.turn.step != TurnStep::BeginningCombat {
                let d = Driver::request(g, u64::MAX);
                assert_eq!(d.reason, Reason::Priority, "{d:?}");
                Driver::pass(g);
            }
        }
    }
    resolve(g);
    checked(g);
}

/// CR 701.10b-c, 611.2c: each row's creatures after each step, as
/// (card, power, toughness).
/// - Unnatural Growth: Glorious Anthem makes Grizzly Bears 3/3 and Storm
///   Crow 2/3; one trigger doubles each from its own layered values (6/6,
///   4/6). Giant Growth then adds +3/+3, and Grizzly Bears' +3/+3 from the
///   doubling stays as read. The Forests put Storm Crow's handle (serial
///   10) before Grizzly Bears' (2) for every seat, so each seat's deltas
///   must follow its own member order.
/// - Unleash Fury: Disfigure makes Wall of Wood −2/1; doubling its
///   power gives it −2/+0 (CR 107.1b), so it is −4/1.
/// - Choose Your Weapon: Two-Weapon Fighting doubles both of Grizzly
///   Bears' values, read before either changes.
#[test]
fn doubling_reads_each_creatures_own_value() {
    let p = |power: i64, toughness: i64| (Quantity::from(power), Quantity::from(toughness));
    type Row<'a> = (
        &'a [&'a str],
        &'a [(&'a str, bool)],
        &'a [(Step, &'a [(u32, i64, i64)])],
    );
    let rows: [Row; 3] = [
        (
            &[UNNATURAL_GROWTH],
            &[
                ("Unnatural Growth", false),
                ("Glorious Anthem", false),
                ("Grizzly Bears", false),
                ("Forest", false),
                ("Forest", false),
                ("Forest", false),
                ("Forest", false),
                ("Forest", false),
                ("Forest", false),
                ("Forest", false),
                ("Storm Crow", false),
                ("Giant Growth", true),
            ],
            &[
                (Step::Combat, &[(2, 6, 6), (10, 4, 6)]),
                (
                    Step::Cast {
                        spell: 11,
                        mode: None,
                        target: 2,
                        lands: &[3],
                    },
                    &[(2, 9, 9), (10, 4, 6)],
                ),
            ],
        ),
        (
            &[UNLEASH_FURY, WALL_OF_WOOD],
            &[
                ("Unleash Fury", true),
                ("Disfigure", true),
                ("Wall of Wood", false),
                ("Swamp", false),
                ("Mountain", false),
                ("Mountain", false),
            ],
            &[
                (
                    Step::Cast {
                        spell: 1,
                        mode: None,
                        target: 2,
                        lands: &[3],
                    },
                    &[(2, -2, 1)],
                ),
                (
                    Step::Cast {
                        spell: 0,
                        mode: None,
                        target: 2,
                        lands: &[4, 5],
                    },
                    &[(2, -4, 1)],
                ),
            ],
        ),
        (
            &[CHOOSE_YOUR_WEAPON],
            &[
                ("Choose Your Weapon", true),
                ("Grizzly Bears", false),
                ("Forest", false),
                ("Forest", false),
                ("Forest", false),
            ],
            &[(
                Step::Cast {
                    spell: 0,
                    mode: Some(1),
                    target: 1,
                    lands: &[2, 3, 4],
                },
                &[(1, 4, 4)],
            )],
        ),
    ];
    for (records, cards, steps) in rows {
        let mut g = game(records, cards);
        for (step, expected) in steps {
            perform(&mut g, *step);
            for (card, power, toughness) in *expected {
                assert_eq!(
                    pt(&g, *card),
                    p(*power, *toughness),
                    "{cards:?} card {card}"
                );
            }
        }
    }
}
