//! A spell rule reads its scope on the spell as it is cast or on the stack
//! (CR 601.2f, 611.3a): the face being cast, a power set by a
//! characteristic-defining ability (CR 208.2a), and the source's chosen
//! creature type. A scope of two alternatives ("Treefolk spells and Shaman
//! spells") changes a spell that is both once. Each board is checked for
//! state validity, a snapshot round trip and journal recovery.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

/// "Creature spells you cast with power 4 or greater cost {2} less to
/// cast." (and an attack trigger)
const GORECLAW: &str = record!("befb211f-37ca-4083-98d4-9ff1f28be3f2");
/// "As this artifact enters, choose a creature type. Creature spells of the
/// chosen type cost {2} less to cast."
const URZAS_INCUBATOR: &str = record!("b380c04b-0bce-4328-8f0a-1425e48bee72");
/// "Treefolk spells and Shaman spells you cast cost {1} less to cast."
const BOSK_BANNERET: &str = record!("b84dedfd-4020-444f-ac5a-54c65c0d0378");
/// "This spell can't be countered. Creature spells you control with power 5
/// or greater can't be countered."
const SPELLBREAKER_BEHEMOTH: &str = record!("cba07472-7212-4411-a9f9-38a48870ad69");
/// Treefolk Shaman, {4}{G}.
const EVERBARK_SHAMAN: &str = record!("cf319bc8-2aed-4c2c-8ae0-b669d2cf613e");
/// "Dungrove Elder's power and toughness are each equal to the number of
/// Forests you control." {2}{G}
const DUNGROVE_ELDER: &str = record!("32083c9f-04c6-4b6f-9e24-cc8f3cae3e3e");
const COUNTERSPELL: &str = record!("cc187110-1148-4090-bbb8-e205694a39f5");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen spell-scope witness must lower: {result:?}");
    };
    definition.validate().unwrap();
    *definition
}

/// Seat 0's main phase with `cards` (name, seat, in hand) in order, so card
/// `i` is `CardId(i)`.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    catalog.definitions.extend(
        [
            GORECLAW,
            URZAS_INCUBATOR,
            BOSK_BANNERET,
            SPELLBREAKER_BEHEMOTH,
            EVERBARK_SHAMAN,
            DUNGROVE_ELDER,
            COUNTERSPELL,
        ]
        .map(lowered),
    );
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut b = Board::new(catalog, "cap70-spell-scope").step(TurnStep::PrecombatMain);
    for (name, seat, in_hand) in cards {
        b = b.permanent_or_hand(name, *seat, *seat, *in_hand);
    }
    Game::with_trace(
        b.libraries("Island", 8).seed([70; 32]).prepare(),
        TraceMode::Detailed,
    )
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority, naming Dinosaur for any creature-type choice, until the
/// stack is empty.
fn resolve(g: &mut Game) {
    let dinosaur = mtg_contracts::kir::CreatureType::from_name("Dinosaur").unwrap();
    for _ in 0..32 {
        let d = Driver::request(g, u64::MAX);
        if let Ok(answer) = d.pick_one(&Candidate::CreatureType { kind: dinosaur }) {
            g.respond(d.player, d.id, answer).unwrap();
            continue;
        }
        if g.state.rules.stack.is_empty() && d.reason == Reason::Priority {
            return;
        }
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        Driver::pass(g);
    }
    panic!("the stack did not empty");
}

fn mana(generic: i64, colored: &[Color]) -> ManaCost {
    ManaCost {
        generic: Quantity::from(generic),
        colored: colored.to_vec(),
    }
}

/// What a row reads of one card in seat 0's hand.
enum Read {
    /// Its cast cost.
    Cost(ManaCost),
    /// Cast with these lands, then countered by seat 1's Counterspell
    /// (`counter`) paid with `islands`: whether it still resolves.
    Resolves {
        lands: &'static [u32],
        counter: u32,
        islands: &'static [u32],
        resolves: bool,
    },
}

fn read(g: &mut Game, card: u32, read: &Read) {
    match read {
        Read::Cost(cost) => {
            let QueryResult::Complete(QueryValue::Observation(view)) =
                g.observe(PlayerId(0), Budget::unlimited())
            else {
                panic!("no observation");
            };
            // Each row's hand holds one copy of each card it reads.
            let oracle_id = &g.state.rules.cards[&CardId(card)].oracle_id;
            let handle = &view
                .view
                .objects
                .iter()
                .find(|o| {
                    o.zone == (Zone::Hand { owner: PlayerId(0) }) && &o.oracle_id == oracle_id
                })
                .unwrap()
                .handle;
            assert_eq!(
                &g.quote_cast_cost(PlayerId(0), handle, None).unwrap(),
                cost,
                "card {card}"
            );
        }
        Read::Resolves {
            lands,
            counter,
            islands,
            resolves,
        } => {
            Driver::cast(g, CardId(card));
            Driver::pay(g, lands);
            let spell = g.state.rules.stack[0].id;
            Driver::pass(g);
            Driver::cast(g, CardId(*counter));
            let d = Driver::request(g, u64::MAX);
            let answer = d.pick_one(&Candidate::Stack { stack: spell }).unwrap();
            g.respond(d.player, d.id, answer).unwrap();
            Driver::pay(g, islands);
            checked(g);
            resolve(g);
            let zone = g.current(g.object_id(CardId(card)).unwrap()).unwrap().zone;
            assert_eq!(
                zone == Zone::Battlefield,
                *resolves,
                "card {card}: {zone:?}"
            );
        }
    }
}

/// CR 601.2f, 611.3a: each row reads spells in seat 0's hand under one
/// spell rule, after `setup` (cast card 0 with these lands) if any.
/// - Goreclaw reads each spell's power: Colossal Dreadmaw (6) and Dungrove
///   Elder, whose characteristic-defining power is the four Forests, cost
///   {2} less; Grizzly Bears (2) does not.
/// - Bosk Banneret takes {1} once from Everbark Shaman, a Treefolk Shaman,
///   and {1} from Vampire Nighthawk, a Shaman; not from Colossal Dreadmaw.
/// - Urza's Incubator, cast and named Dinosaur, reads the chosen type.
/// - Spellbreaker Behemoth: Counterspell does not counter Colossal
///   Dreadmaw (6), and counters Grizzly Bears (2).
#[test]
fn a_spell_rule_reads_the_spell_as_it_is_cast() {
    use Color::{B, G};
    let forests = |n| vec![("Forest", 0, false); n];
    let row =
        |head: &[(&'static str, u8, bool)], lands: usize, tail: &[(&'static str, u8, bool)]| {
            let mut cards = head.to_vec();
            cards.extend(forests(lands));
            cards.extend_from_slice(tail);
            cards
        };
    // (seat 0's and 1's cards, setup lands, reads (hand card, read))
    type Row = (
        Vec<(&'static str, u8, bool)>,
        Option<&'static [u32]>,
        Vec<(u32, Read)>,
    );
    let rows: [Row; 4] = [
        (
            row(
                &[
                    ("Goreclaw, Terror of Qal Sisma", 0, false),
                    ("Colossal Dreadmaw", 0, true),
                    ("Grizzly Bears", 0, true),
                    ("Dungrove Elder", 0, true),
                ],
                4,
                &[],
            ),
            None,
            vec![
                (1, Read::Cost(mana(2, &[G, G]))),
                (2, Read::Cost(mana(1, &[G]))),
                (3, Read::Cost(mana(0, &[G]))),
            ],
        ),
        (
            row(
                &[
                    ("Bosk Banneret", 0, false),
                    ("Everbark Shaman", 0, true),
                    ("Vampire Nighthawk", 0, true),
                    ("Colossal Dreadmaw", 0, true),
                ],
                0,
                &[],
            ),
            None,
            vec![
                (1, Read::Cost(mana(3, &[G]))),
                (2, Read::Cost(mana(0, &[B, B]))),
                (3, Read::Cost(mana(4, &[G, G]))),
            ],
        ),
        (
            row(
                &[
                    ("Urza's Incubator", 0, true),
                    ("Colossal Dreadmaw", 0, true),
                    ("Grizzly Bears", 0, true),
                ],
                3,
                &[],
            ),
            Some(&[3, 4, 5]),
            vec![
                (1, Read::Cost(mana(2, &[G, G]))),
                (2, Read::Cost(mana(1, &[G]))),
            ],
        ),
        (
            row(
                &[
                    ("Spellbreaker Behemoth", 0, false),
                    ("Colossal Dreadmaw", 0, true),
                    ("Grizzly Bears", 0, true),
                ],
                6,
                &[
                    ("Counterspell", 1, true),
                    ("Island", 1, false),
                    ("Island", 1, false),
                ],
            ),
            None,
            vec![
                (
                    1,
                    Read::Resolves {
                        lands: &[3, 4, 5, 6, 7, 8],
                        counter: 9,
                        islands: &[10, 11],
                        resolves: true,
                    },
                ),
                (
                    2,
                    Read::Resolves {
                        lands: &[3, 4],
                        counter: 9,
                        islands: &[10, 11],
                        resolves: false,
                    },
                ),
            ],
        ),
    ];
    for (cards, setup, reads) in rows {
        for (card, probe) in &reads {
            let mut g = game(&cards);
            if let Some(lands) = setup {
                Driver::cast(&mut g, CardId(0));
                Driver::pay(&mut g, lands);
                resolve(&mut g);
            }
            checked(&g);
            read(&mut g, *card, probe);
        }
    }
}
