//! A static rule's condition reads the game as it is now, fully layered,
//! each time the rule applies (CR 604.1, 611.3a, 613): a spell's own cost
//! change as its total locks (CR 601.2f) and a creature's combat rule as
//! attackers are declared (CR 508.1c). "You" is the static's controller and
//! "another" excludes the static's own permanent. Each board is checked for
//! state validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "This spell costs {3} less to cast if you control a creature with power
/// 4 or greater. Change the target of target spell or ability with a
/// single target."
const BOLT_BEND: &str = record!("c20a96f7-aa5a-4c15-b8b1-806685c99b27");
/// "This spell costs {1} less to cast if you control a creature with
/// flying. Draw two cards."
const WINGED_WORDS: &str = record!("c623aeb1-e6d4-48fe-bd2a-a7a6729aa4df");
/// "This creature can't attack or block unless you control another creature
/// with power 4 or greater." (4/3)
const TIGER_DILLO: &str = record!("b6e82d4f-4fbf-495c-bebd-982d2a855ad0");
/// "This spell costs {3} less to cast if a creature died this turn."
const BONE_PICKER: &str = record!("2edf106d-f504-430e-ad9c-50fc95b0ad9c");
/// "Sacrifice a creature: Add {C}{C}."
const ASHNODS_ALTAR: &str = record!("4d18bcba-a346-445e-a182-6cc30b7e066d");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen rule-condition witness must lower: {result:?}");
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
    let mut b = Board::new(catalog, "cap69-rule-condition").step(TurnStep::PrecombatMain);
    for (name, in_hand) in cards {
        b = b.permanent_or_hand(name, 0, 0, *in_hand);
    }
    Game::with_trace(
        b.libraries("Island", 8).seed([29; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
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

fn mana(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: Quantity::from(generic),
        colored: colored.to_vec(),
    }
}

/// A spell cast on one target and the lands that pay it.
type Cast = (u32, u32, &'static [u32]);

/// What a row reads: a hand card's cast cost, with a spell first put on
/// the stack for it to target, or whether a creature may attack.
#[derive(Clone, Copy)]
enum Read {
    Cost {
        oracle_id: &'static str,
        stack: Option<Cast>,
    },
    Attacks {
        card: u32,
    },
}

fn cast(g: &mut Game, (spell, target, lands): Cast) {
    Driver::cast(g, CardId(spell));
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let answer = d.targets(vec![Driver::object(g, target)]);
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(g, lands);
}

#[derive(Debug, PartialEq)]
enum Value {
    Cost(ManaCost),
    Attacks(bool),
}

fn read(g: &mut Game, read: Read) -> Value {
    match read {
        Read::Cost { oracle_id, stack } => {
            if let Some(spell) = stack {
                cast(g, spell);
                checked(g);
            }
            let QueryResult::Complete(QueryValue::Observation(view)) =
                g.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!("no observation");
            };
            let card = view
                .view
                .objects
                .iter()
                .find(|o| o.oracle_id == oracle_id)
                .unwrap();
            Value::Cost(g.quote_cast_cost(PlayerId(0), &card.handle, None).unwrap())
        }
        Read::Attacks { card } => {
            let object = Driver::object(g, card);
            for _ in 0..16 {
                let d = Driver::request(g, u64::MAX);
                if d.reason == Reason::Attackers {
                    checked(g);
                    let Shape::Pick { slots, .. } = &d.shape else {
                        panic!("expected an attackers pick, got {:?}", d.shape);
                    };
                    let subject = d.index(&Candidate::Object { object });
                    return Value::Attacks(
                        subject.is_some() && slots.iter().any(|slot| slot.subject == subject),
                    );
                }
                assert_eq!(d.reason, Reason::Priority, "{d:?}");
                Driver::pass(g);
            }
            panic!("no attackers decision");
        }
    }
}

/// CR 604.1, 611.3a, 613: each row reads its rule before and after one
/// spell changes the board (spell, its target, the lands that pay it).
/// - Bolt Bend: Giant Growth makes Grizzly Bears 5/5, so the reduction
///   reads the layer-7c power. Its cost is read with a second Giant Growth
///   on the stack for it to target (CR 601.2c).
/// - Winged Words: the reduction holds while you control Storm Crow, not
///   after Murder.
/// - Tiger-Dillo (itself 4/3) can't attack beside 2/2 Grizzly Bears, and
///   can once Giant Growth makes them 5/5.
/// - Bone Picker: Murder kills Grizzly Bears, so a creature died this turn.
#[test]
fn a_static_rule_reads_the_current_game() {
    use Color::{B, R, U};
    // (record, seat 0's cards (name, in hand), change, read, before/after)
    type Row<'a> = (&'a str, &'a [(&'a str, bool)], Cast, Read, [Value; 2]);
    let rows: [Row; 4] = [
        (
            BOLT_BEND,
            &[
                ("Bolt Bend", true),
                ("Grizzly Bears", false),
                ("Giant Growth", true),
                ("Forest", false),
                ("Giant Growth", true),
                ("Forest", false),
            ],
            (2, 1, &[3]),
            Read::Cost {
                oracle_id: "c20a96f7-aa5a-4c15-b8b1-806685c99b27",
                stack: Some((4, 1, &[5])),
            },
            [Value::Cost(mana(3, &[R])), Value::Cost(mana(0, &[R]))],
        ),
        (
            WINGED_WORDS,
            &[
                ("Winged Words", true),
                ("Storm Crow", false),
                ("Murder", true),
                ("Swamp", false),
                ("Swamp", false),
                ("Swamp", false),
            ],
            (2, 1, &[3, 4, 5]),
            Read::Cost {
                oracle_id: "c623aeb1-e6d4-48fe-bd2a-a7a6729aa4df",
                stack: None,
            },
            [Value::Cost(mana(1, &[U])), Value::Cost(mana(2, &[U]))],
        ),
        (
            TIGER_DILLO,
            &[
                ("Tiger-Dillo", false),
                ("Grizzly Bears", false),
                ("Giant Growth", true),
                ("Forest", false),
            ],
            (2, 1, &[3]),
            Read::Attacks { card: 0 },
            [Value::Attacks(false), Value::Attacks(true)],
        ),
        (
            BONE_PICKER,
            &[
                ("Bone Picker", true),
                ("Grizzly Bears", false),
                ("Murder", true),
                ("Swamp", false),
                ("Swamp", false),
                ("Swamp", false),
            ],
            (2, 1, &[3, 4, 5]),
            Read::Cost {
                oracle_id: "2edf106d-f504-430e-ad9c-50fc95b0ad9c",
                stack: None,
            },
            [Value::Cost(mana(3, &[B])), Value::Cost(mana(0, &[B]))],
        ),
    ];
    for (record, cards, change, probe, values) in rows {
        for (changed, value) in [false, true].into_iter().zip(values) {
            let mut g = game(&[record], cards);
            if changed {
                cast(&mut g, change);
                resolve(&mut g);
            }
            checked(&g);
            assert_eq!(read(&mut g, probe), value, "{cards:?} changed: {changed}");
        }
    }
    // CR 601.2f: the total locks as it is determined. Sacrificing Storm
    // Crow to Ashnod's Altar while paying keeps Winged Words at {1}{U}.
    let mut g = game(
        &[WINGED_WORDS, ASHNODS_ALTAR],
        &[
            ("Winged Words", true),
            ("Storm Crow", false),
            ("Ashnod's Altar", false),
            ("Island", false),
        ],
    );
    Driver::cast(&mut g, CardId(0));
    let d = Driver::request(&mut g, u64::MAX);
    let locked = mana(1, &[U]);
    assert_eq!(g.state.rules.stack.last().unwrap().total_cost, locked);
    let altar = Driver::object(&g, 2);
    let source = d
        .index(&Candidate::Action {
            action: Action::ActivateMana { object: altar },
        })
        .unwrap();
    Driver::answer(
        &mut g,
        u64::MAX,
        Answer::Pay {
            pay: PayAnswer::Activate { source },
        },
    );
    assert_eq!(
        Driver::request(&mut g, u64::MAX).reason,
        Reason::SacrificeCost
    );
    let crow = Driver::object(&g, 1);
    Driver::pick_object(&mut g, crow);
    checked(&g);
    Driver::pay(&mut g, &[3]);
    let entry = g.state.rules.stack.last().unwrap();
    assert_eq!(entry.total_cost, locked);
    assert_eq!(entry.paid, Some(locked));
    resolve(&mut g);
    checked(&g);
}
