//! Revealing cards from the top of your library until a card matching a
//! filter is revealed, putting that card into your hand or onto the
//! battlefield and the rest on the bottom of your library in a random order
//! (CR 701.20a, 401.4, 608.2c), from pinned Oracle text. Every finished
//! resolution replays in all trace modes at quanta 1 and u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CLIFFTOP_LOOKOUT: &str = r7!("446db5a4-21b0-44c1-b12b-d365313dd67a");
const EVOLUTIONARY_LEAP: &str = r7!("44cf5ef4-2b0f-4d9d-bf87-8835424721d0");
const ATLA_PALANI: &str = r7!("b56cebe0-3752-4ce5-afbd-911543784015");
const HERMIT_DRUID: &str = r7!("16f6438d-2a29-41cb-bf0c-4d02bd66112b");

const P0: PlayerId = PlayerId(0);

fn board() -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [CLIFFTOP_LOOKOUT, EVOLUTIONARY_LEAP, ATLA_PALANI] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("reveal witness failed to lower: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "reveal-until")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([13; 32])
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    assert_restorable(g);
}

/// Resolve to an empty stack, then prove replay from the journal.
fn settle(g: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("no empty-stack priority");
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn library(g: &Game) -> Vec<CardId> {
    g.state.rules.libraries[&P0].clone()
}

/// The last `n` cards of the library, as a sorted set.
fn bottom(g: &Game, n: usize) -> Vec<CardId> {
    let library = library(g);
    let mut cards = library[library.len() - n..].to_vec();
    cards.sort();
    cards
}

/// Activate `source`'s first ability, paying `lands` and sacrificing
/// `sacrifice` (CR 602.2b, 701.21a).
fn activate_sacrificing(g: &mut Game, source: u32, lands: &[u32], sacrifice: ObjectId) {
    let object = Driver::object(g, source);
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(g, lands);
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.reason, Reason::SacrificeCost, "{d:?}");
    let pick = d.index(&Candidate::Object { object: sacrifice }).unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![pick]],
        },
    )
    .unwrap();
}

/// Clifftop Lookout: the first land revealed enters tapped; the cards
/// revealed above it go to the bottom and the card below it is the new top.
#[test]
fn clifftop_lookout_puts_the_land_onto_the_battlefield_tapped() {
    // Cards: 0 Clifftop Lookout, 1-3 Forest, then P0's library 4-5 Grizzly
    // Bears, 6 Forest, 7 Grizzly Bears, then each seat's Islands.
    let mut b = board().permanent_or_hand("Clifftop Lookout", 0, 0, true);
    for _ in 0..3 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let b = b
        .library_card("Grizzly Bears", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 0)
        .library_card("Grizzly Bears", 0)
        .libraries("Island", 4);
    let mut g = Game::new(b.prepare());
    let rest = [Driver::object(&g, 4), Driver::object(&g, 5)];
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3]);
    settle(&mut g);
    assert_eq!(zone(&g, 6), Zone::Battlefield);
    assert!(g.current(Driver::object(&g, 6)).unwrap().tapped);
    assert_eq!(library(&g)[0], CardId(7));
    assert_eq!(bottom(&g, 2), vec![CardId(4), CardId(5)]);
    assert_eq!(library(&g).len(), 7);
    // CR 400.7, 401.4: the rest never leave the library, so they stay the
    // same objects and move in one random bottom placement, with no zone
    // change of their own.
    assert_eq!([Driver::object(&g, 4), Driver::object(&g, 5)], rest);
    let mut placed = Vec::new();
    for event in g.trace().occurrences() {
        match &event.proposed {
            ProposedEvent::PlaceInLibrary {
                owner,
                cards,
                end,
                random,
            } => placed.push((*owner, cards.clone(), *end, *random)),
            ProposedEvent::Move { object, .. } => {
                assert!(!rest.contains(object), "{object:?} changed zones");
            }
            _ => {}
        }
    }
    let [(P0, cards, LibraryEnd::Bottom, true)] = placed.as_slice() else {
        panic!("expected one random bottom placement: {placed:?}");
    };
    let mut cards = cards.clone();
    cards.sort();
    assert_eq!(cards, rest.to_vec());
}

/// Evolutionary Leap: the first creature card revealed goes to its owner's
/// hand; with no creature card left every revealed card goes to the bottom
/// and nothing is put into the hand (CR 701.20a).
#[test]
fn evolutionary_leap_finds_a_creature_or_reveals_the_whole_library() {
    for found in [true, false] {
        // Cards: 0 Evolutionary Leap, 1 Forest, 2 Grizzly Bears, then P0's
        // library: 3 Island, 4 Grizzly Bears (when found), Islands.
        let mut b = board()
            .permanent_or_hand("Evolutionary Leap", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .library_card("Island", 0);
        if found {
            b = b.library_card("Grizzly Bears", 0);
        }
        let mut g = Game::new(b.libraries("Island", 3).prepare());
        let size = library(&g).len();
        let bears = Driver::object(&g, 2);
        activate_sacrificing(&mut g, 0, &[1], bears);
        settle(&mut g);
        assert_eq!(zone(&g, 2), Zone::Graveyard { owner: P0 });
        if found {
            assert_eq!(zone(&g, 4), Zone::Hand { owner: P0 });
            assert_eq!(library(&g).len(), size - 1);
            assert_eq!(library(&g).last(), Some(&CardId(3)));
            assert_eq!(library(&g)[0], CardId(5));
        } else {
            let hand = g
                .state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == Zone::Hand { owner: P0 })
                .count();
            assert_eq!(hand, 0);
            let mut all = library(&g);
            all.sort();
            assert_eq!(all, (3..3 + size as u32).map(CardId).collect::<Vec<_>>());
        }
    }
}

/// Atla Palani and Evolutionary Leap: sacrificing an Egg to the Leap
/// triggers Atla, whose reveal resolves first and puts the first creature
/// card onto the battlefield; the Leap's reveal then finds the next one
/// (CR 603.3, 608.1).
#[test]
fn atla_palani_reveals_before_the_leap_that_sacrificed_its_egg() {
    // Cards: 0 Atla Palani, 1 Evolutionary Leap, 2-4 Forest, then P0's
    // library: 5 Island, 6-7 Grizzly Bears, then each seat's Islands.
    let mut b = board()
        .permanent_or_hand("Atla Palani, Nest Tender", 0, 0, false)
        .permanent_or_hand("Evolutionary Leap", 0, 0, false);
    for _ in 0..3 {
        b = b.permanent_or_hand("Forest", 0, 0, false);
    }
    let b = b
        .library_card("Island", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Grizzly Bears", 0)
        .libraries("Island", 3);
    let mut g = Game::new(b.prepare());
    let before: Vec<CardId> = g.state.rules.objects.keys().collect();
    let atla = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: atla,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[2, 3]);
    settle(&mut g);
    let egg = g
        .state
        .rules
        .objects
        .iter()
        .find(|(id, o)| !before.contains(id) && o.zone == Zone::Battlefield)
        .map(|(id, _)| Driver::object(&g, id.0))
        .expect("Egg token");
    activate_sacrificing(&mut g, 1, &[4], egg);
    settle(&mut g);
    assert_eq!(zone(&g, 6), Zone::Battlefield);
    assert_eq!(zone(&g, 7), Zone::Hand { owner: P0 });
    assert_eq!(library(&g).last(), Some(&CardId(5)));
}

/// Negative neighbour: the rest put somewhere other than the bottom of the
/// library rejects.
#[test]
fn other_destinations_for_the_rest_reject() {
    let mtg_compiler::CompileResult::Unsupported { reason, .. } =
        mtg_witness::compile_pinned(HERMIT_DRUID)
    else {
        panic!("Hermit Druid must reject");
    };
    assert_eq!(reason, "account:other:context");
}
