//! CR 608.2c, 700.1: one instruction naming several objects ("A and B")
//! acts on them as one set, in one event. Announced parts are one
//! `Targets`, filters of one zone one `Matching`, and parts of different
//! shapes one `Union`.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/cards/",
            $id,
            ".json"
        ))
    };
}

const WORD_OF_UNDOING: &str = record!("2597a1ee-fe9e-44b5-a5e3-d34332c6c123");
const RELIC_CRUSH: &str = record!("92381398-94f6-471f-874a-b5894e6f9487");
const IN_GARRUKS_WAKE: &str = record!("a6899b94-427d-4851-a474-4087e0a0918a");
const EATEN_BY_SPIDERS: &str = record!("d4c04cec-3a0d-4e86-95ed-8d367fe7220d");
// Board pieces: a white Aura, a green Aura, an Equipment, a planeswalker.
const SENTINELS_EYES: &str = record!("0a7d6489-b239-4ce8-aea3-7b5d0e436f70");
const BRIAR_SHIELD: &str = record!("9d437391-d476-4976-8714-6a1d3185ab52");
const PARADISE_MANTLE: &str = record!("c1121b83-1ba2-473d-89c9-e3bbd4529072");
const JACE_BELEREN: &str = record!("cc2b6e58-2d6f-495e-95f3-9496105c4cba");
// Attachment hosts beyond creatures: an Aura on a land, a Curse on a player.

fn lowered(raw: &str) -> Definition {
    match mtg_witness::compile_pinned(raw) {
        mtg_compiler::CompileResult::Lowered { definition } => *definition,
        other => panic!("fixture must lower: {other:?}"),
    }
}

fn game(records: &[&str], rows: &[(&str, u8, u8, bool)], attached: &[(u32, u32)]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let definition = lowered(raw);
        if catalog
            .definition_by_oracle_id(&definition.oracle_id)
            .is_none()
        {
            catalog.definitions.push(definition);
        }
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "simultaneous-set-witness").step(TurnStep::PrecombatMain);
    for &(name, owner, controller, hand) in rows {
        board = board.permanent_or_hand(name, owner, controller, hand);
    }
    let mut g = Game::new(board.libraries("Plains", 4).prepare());
    for &(attachment, host) in attached {
        let host = Driver::object(&g, host);
        let o = g.state.rules.objects.get_mut(&CardId(attachment)).unwrap();
        o.attached_to = Some(AttachmentHost::Object(host));
        o.attachment_timestamp = Some(1);
    }
    g
}

/// Answers the announced target slots, one list per slot (an empty list
/// leaves an "up to one" slot unchosen), then pays with `lands`.
fn announce(g: &mut Game, slots: &[&[u32]], lands: &[u32]) {
    if slots.is_empty() {
        return Driver::pay(g, lands);
    }
    let r = Driver::request(g, u64::MAX);
    assert!(
        matches!(r.reason, Reason::Targets { .. }),
        "target request: {r:?}"
    );
    let picks = slots
        .iter()
        .map(|slot| {
            slot.iter()
                .map(|card| {
                    r.index(&Candidate::Object {
                        object: Driver::object(g, *card),
                    })
                    .unwrap()
                })
                .collect()
        })
        .collect();
    Driver::answer(g, u64::MAX, Answer::Pick { picks });
    // A cost of {T} alone asks for no mana.
    if lands.is_empty() && !matches!(Driver::request(g, u64::MAX).reason, Reason::Mana { .. }) {
        return;
    }
    Driver::pay(g, lands);
}

fn cast(g: &mut Game, card: u32, slots: &[&[u32]], lands: &[u32]) {
    Driver::cast(g, CardId(card));
    announce(g, slots, lands);
}

/// Passes priority until the stack is empty.
fn settle(g: &mut Game) {
    for _ in 0..8 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.stack.is_empty() {
            return;
        }
        assert_eq!(r.reason, Reason::Priority, "unexpected request {r:?}");
        Driver::pass(g);
    }
    panic!("stack did not resolve");
}

fn zone(g: &Game, card: u32) -> Zone {
    g.state.rules.objects[&CardId(card)].zone
}

fn hand(seat: u8) -> Zone {
    Zone::Hand {
        owner: PlayerId(seat),
    }
}

fn graveyard(seat: u8) -> Zone {
    Zone::Graveyard {
        owner: PlayerId(seat),
    }
}

/// Word of Undoing returns the creature and only the white Auras its
/// caster owns attached to it; the rest fall off and go to graveyards
/// (CR 704.5m). A white Aura on another creature stays.
#[test]
fn word_of_undoing_returns_the_target_with_your_white_auras() {
    let mut g = game(
        &[WORD_OF_UNDOING, SENTINELS_EYES, BRIAR_SHIELD],
        &[
            ("Word of Undoing", 0, 0, true),    // 0
            ("Island", 0, 0, false),            // 1
            ("Grizzly Bears", 1, 1, false),     // 2: the target
            ("Sentinel's Eyes", 0, 1, false),   // 3: white, yours
            ("Sentinel's Eyes", 1, 1, false),   // 4: white, not yours
            ("Briar Shield", 0, 1, false),      // 5: yours, green
            ("Colossal Dreadmaw", 1, 1, false), // 6
            ("Sentinel's Eyes", 0, 1, false),   // 7: on the other creature
        ],
        &[(3, 2), (4, 2), (5, 2), (7, 6)],
    );
    cast(&mut g, 0, &[&[2]], &[1]);
    settle(&mut g);
    assert_eq!(zone(&g, 2), hand(1));
    assert_eq!(zone(&g, 3), hand(0));
    assert_eq!(zone(&g, 4), graveyard(1));
    assert_eq!(zone(&g, 5), graveyard(0));
    assert_eq!(zone(&g, 7), Zone::Battlefield);
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}

/// Relic Crush destroys the required target, and the "up to one other"
/// target only when it was chosen. An enchantment is a noncreature member.
#[test]
fn relic_crush_destroys_one_or_both_targets() {
    for (slots, second) in [
        (&[&[1u32][..], &[2u32][..]][..], graveyard(1)),
        (&[&[1u32][..], &[][..]][..], Zone::Battlefield),
    ] {
        let mut g = game(
            &[RELIC_CRUSH],
            &[
                ("Relic Crush", 0, 0, true),      // 0
                ("Sol Ring", 1, 1, false),        // 1
                ("Glorious Anthem", 1, 1, false), // 2
                ("Forest", 0, 0, false),          // 3
                ("Forest", 0, 0, false),          // 4
                ("Forest", 0, 0, false),          // 5
                ("Forest", 0, 0, false),          // 6
                ("Forest", 0, 0, false),          // 7
            ],
            &[],
        );
        cast(&mut g, 0, slots, &[3, 4, 5, 6, 7]);
        settle(&mut g);
        assert_eq!(zone(&g, 1), graveyard(1));
        assert_eq!(zone(&g, 2), second);
        assert_recoverable((&g).into());
    }
}

/// In Garruk's Wake destroys the creatures and planeswalkers you don't
/// control, and none of yours.
#[test]
fn in_garruks_wake_destroys_both_kinds_you_dont_control() {
    let mut rows = vec![
        ("In Garruk's Wake", 0, 0, true), // 0
        ("Grizzly Bears", 1, 1, false),   // 1
        ("Jace Beleren", 1, 1, false),    // 2: noncreature
        ("Grizzly Bears", 0, 0, false),   // 3
        ("Jace Beleren", 0, 0, false),    // 4
        ("Sol Ring", 1, 1, false),        // 5
    ];
    rows.extend(std::iter::repeat_n(("Swamp", 0, 0, false), 9));
    let mut g = game(&[IN_GARRUKS_WAKE, JACE_BELEREN], &rows, &[]);
    cast(&mut g, 0, &[], &(6..15).collect::<Vec<_>>());
    settle(&mut g);
    assert_eq!(zone(&g, 1), graveyard(1));
    assert_eq!(zone(&g, 2), graveyard(1));
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    assert_eq!(zone(&g, 4), Zone::Battlefield);
    assert_eq!(zone(&g, 5), Zone::Battlefield);
    assert_recoverable((&g).into());
}

/// Eaten by Spiders destroys the flier and the Equipment attached to it in
/// one event; Equipment on another creature stays.
#[test]
fn eaten_by_spiders_destroys_the_target_and_its_equipment() {
    let mut g = game(
        &[EATEN_BY_SPIDERS, PARADISE_MANTLE],
        &[
            ("Eaten by Spiders", 0, 0, true), // 0
            ("Storm Crow", 1, 1, false),      // 1: the target
            ("Paradise Mantle", 1, 1, false), // 2: on the target
            ("Grizzly Bears", 1, 1, false),   // 3
            ("Paradise Mantle", 1, 1, false), // 4: on another creature
            ("Forest", 0, 0, false),          // 5
            ("Forest", 0, 0, false),          // 6
            ("Forest", 0, 0, false),          // 7
        ],
        &[(2, 1), (4, 3)],
    );
    cast(&mut g, 0, &[&[1]], &[5, 6, 7]);
    settle(&mut g);
    assert_eq!(zone(&g, 1), graveyard(1));
    assert_eq!(zone(&g, 2), graveyard(1));
    assert_eq!(zone(&g, 4), Zone::Battlefield);
    // A forged board has no replay journal to restore from.
    g.validate_state().unwrap();
}
