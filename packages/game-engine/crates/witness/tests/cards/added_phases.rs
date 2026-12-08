//! CR 500.8: effects that add combat and main phases. An added main phase
//! is a postcombat main phase (CR 505.1a); "your second main phase" is the
//! turn's second main phase only (CR 505.1b).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::equipped::pay_to_priority;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CARDS: [&str; 4] = [
    record!("20129459-a386-41eb-899d-1aede3427300"), // Aggravated Assault
    record!("d4f28a4b-d821-4132-bdec-4c528318f8e2"), // Hellkite Charger
    record!("28eb696f-a42c-4444-8139-dfd62029e020"), // Cautious Survivor
    record!("b7f72e54-7e3a-4720-be69-fc8c5eb4c190"), // Crumbling Colossus
];

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in CARDS {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("added-phase witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

/// Seat 0's precombat main phase. Each entry is (name, in hand) for seat 0;
/// object ids follow the order.
fn game(cards: &[(&str, bool)]) -> Game {
    let mut board = Board::new(catalog(), "added-phases").step(TurnStep::PrecombatMain);
    for &(name, hand) in cards {
        board = board.permanent_or_hand(name, 0, 0, hand);
    }
    let mut g = Game::with_trace(board.libraries("Island", 8).prepare(), TraceMode::Detailed);
    Driver::request(&mut g, u64::MAX);
    g
}

fn life(g: &Game, seat: PlayerId) -> Quantity {
    g.state.rules.players[usize::from(seat.0)].life.clone()
}

fn plus(life: &Quantity, n: i64) -> Quantity {
    let mut out = life.clone();
    out.add(&Quantity::from(n));
    out
}

/// The kinds of this turn's phases so far, `true` for an added one.
fn phases(g: &Game) -> Vec<(Phase, bool)> {
    let schedule = &g.state.rules.turn.schedule;
    schedule
        .begun
        .iter()
        .map(|entry| (entry.phase, entry.added))
        .collect()
}

/// Seat 0 activates Aggravated Assault (board id `assault`) as a sorcery
/// and it resolves.
fn assault(g: &mut Game, assault: u32) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object: Driver::object(g, assault),
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    pay_to_priority(g, u64::MAX, vec![]);
    while !g.state.rules.stack.is_empty() {
        let d = Driver::request(g, u64::MAX);
        let pass = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, pass).unwrap();
    }
    Driver::request(g, u64::MAX);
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
                    .map(|id| Driver::object(g, *id))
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
                pay_to_priority(g, u64::MAX, vec![]);
                continue;
            }
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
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
    let mountains = |n| std::iter::repeat_n(("Mountain", false), n);

    // Assault in the precombat main: its added main is the second main, a
    // main phase for land plays; again there, another combat and main come
    // before the turn's own combat, which still comes. The Survivor attacks
    // in each added combat and is tapped in every later main phase.
    let mut cards = vec![("Aggravated Assault", false), ("Cautious Survivor", false)];
    cards.extend(mountains(10));
    cards.push(("Mountain", true));
    let mut g = game(&cards);
    let (start, foe) = (life(&g, P0), life(&g, P1));
    assault(&mut g, 0);
    play(&mut g, &[1], &mut vec![], |g| {
        at(TurnStep::PostcombatMain, 2)(g) && life(g, P0) == plus(&start, 2)
    });
    let land = Driver::object(&g, 12);
    Driver::action(&mut g, Action::PlayLand { object: land });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(g.state.rules.turn.lands_played, 1);
    assault(&mut g, 0);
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
    assert_eq!(life(&g, P0), plus(&start, 2));
    assert!(life(&g, P1) < foe);

    // Assault in the postcombat main: that main was the second; its added
    // main is the third and gains nothing.
    let mut cards = vec![("Aggravated Assault", false), ("Cautious Survivor", false)];
    cards.extend(mountains(5));
    let mut g = game(&cards);
    let start = life(&g, P0);
    play(&mut g, &[1], &mut vec![], |g| {
        at(TurnStep::PostcombatMain, 2)(g) && life(g, P0) == plus(&start, 2)
    });
    assault(&mut g, 0);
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
    assert_eq!(life(&g, P0), plus(&start, 2));

    // Hellkite Charger: paid, it untaps and attacks again in an added
    // combat; unpaid, the turn has one combat. Crumbling Colossus's delayed
    // "sacrifice it at end of combat", made in the first combat, fires once
    // at that combat's end (CR 603.7b), so it misses the added combat; the
    // driver restores and recovers at every position in between.
    for paid in [true, false] {
        let mut cards = vec![("Hellkite Charger", false), ("Crumbling Colossus", false)];
        cards.extend(mountains(7));
        let mut g = game(&cards);
        let foe = life(&g, P1);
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
        assert_eq!(
            life(&g, P1),
            plus(&foe, if paid { -17 } else { -12 }),
            "paid {paid}"
        );
    }
}
