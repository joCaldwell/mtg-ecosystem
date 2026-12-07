//! Track 3A waves W4 and W6: library search, shuffle, scry and surveil from
//! exact current-cut source, on seeded private boards. Every choice is checked
//! for state validity, an exact snapshot round trip and per-seat privacy;
//! every finished resolution replays from its journal.
//! Pinned CR 401.2, 608.2d, 608.2h, 701.22a-d, 701.23a-e, 701.24a,
//! 701.25a-d, 800.4a, 903.9b:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
mod counted_search;
mod grouped_search;
mod hand_choices;
mod inspections;
mod placements;
mod player_antecedents;
mod prefix_choices;
mod pronoun_antecedents;
mod public_graveyard_shuffle;
mod revealed_prefix;

use mtg_contracts::kir::{LibraryPartitionDestination, Tiers, definition_tiers};
use mtg_core::testkit::*;
use serde_json::{Value, json};

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const TO_BOTTOM: Reason<Rules> = Reason::LibraryPartition {
    destination: LibraryPartitionDestination::Bottom,
};
const TO_GRAVEYARD: Reason<Rules> = Reason::LibraryPartition {
    destination: LibraryPartitionDestination::Graveyard,
};

const RAMPANT_GROWTH: &str = record!("8539f295-5d58-4436-a73a-b9277c4c7795");
const DEMONIC_TUTOR: &str = record!("82004860-e589-4e38-8d61-8c0210e4ea39");
const EVOLVING_WILDS: &str = record!("a75445d3-1303-4bb5-89ad-26ea93fecd48");
const TERRAMORPHIC_EXPANSE: &str = record!("1bd3e453-aa21-4ee6-95c2-d6d920ee8e7a");
const FLOODED_STRAND: &str = record!("f3c7af78-a77d-4134-82a2-a5ce84285a84");
const PATH_TO_EXILE: &str = record!("d683d985-9888-4d21-8b5f-69e69ce4a03b");
const OPT: &str = record!("713332c1-5bd8-400f-bfff-c1ca0697a043");
const PREORDAIN: &str = record!("ac641490-ca14-48d7-8cc4-b69ce984befa");
const CONSIDER: &str = record!("4c9bcba6-87b5-4fb3-97ee-6fe5b739337d");
const CULTIVATE: &str = record!("8b755881-a72d-4e21-a369-d2924eb4585a");
const KODAMAS_REACH: &str = record!("1593ea18-2f2f-4ab4-83fb-6ccc0bec8a90");
const TROOP_OF_PONIES: &str = record!("bb52b3c3-09f0-4506-b7c0-250ab0b91866");
const BEACON_OF_DESTRUCTION: &str = record!("15feb59b-bbbe-462a-8d38-d20735bbc2f3");
const OBLATION: &str = record!("860e744d-899c-43c7-84bb-d52c69d2f45a");
const NATURAL_OBSOLESCENCE: &str = record!("fbafbe3a-3980-4457-a77b-3f72df7b3329");
const ANTICIPATE: &str = record!("a97da5a9-17fc-4367-81e1-17ff81601a63");
const IMPULSE: &str = record!("f6bd2902-7f8b-419e-bbc7-bcab0c1b7e01");
const ARMILLARY_SPHERE: &str = record!("3963140c-da67-43e6-9514-fe9dc0a43c4d");
const CRYSTAL_BALL: &str = record!("bd85fe4d-1d62-416f-ac2d-e287911c84e3");
const SINISTER_STARFISH: &str = record!("58321467-41d6-4419-bcb2-cd3e60f677b3");
const TIME_OF_NEED: &str = record!("4f2adfd0-c8ab-4bcc-ae55-cb0e798aec7f");
const FARSEEK: &str = record!("495e52e6-4c2b-4574-9474-eadbdcc8b4ac");
const SKYSHROUD_CLAIM: &str = record!("376c9d3f-21d3-4251-bb6a-026fa9e1b0e1");
const HALLOWED_FOUNTAIN: &str = record!("f1750962-a87c-49f6-b731-02ae971ac6ea");
const TEMPLE_GARDEN: &str = record!("f413a83d-a40d-434c-b20a-4c707c0527fa");
const BREEDING_POOL: &str = record!("20283c4a-f1f0-42f0-bc08-6da87474426b");
const ZUR_THE_ENCHANTER: &str = record!("d7950018-d744-48a8-81aa-0d8384703f48");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const ZOETIC_CAVERN: &str = record!("3763de30-28e1-4689-a71c-07d2fea3a466");
const SETESSAN_TRAINING: &str = record!("3ff3b9c4-80ec-44d9-99ec-6fea3a86468b");
const EYES_OF_THE_WATCHER: &str = record!("350b3c1c-b37e-4279-9b49-0fb93c5e7e33");
const RUNIC_SHOT: &str = record!("aa597788-4149-48b8-9f43-8c0de063eb68");
const CALMING_VERSE: &str = record!("c70ae479-0bd1-481c-885f-16bfa096cf58");
const KNIGHT_OF_THE_MISTS: &str = record!("e9893534-3d05-42c2-93ff-f28ffae89aa3");

const SEED: [u8; 32] = [7; 32];

/// A seeded board whose catalog adds `cards`, each compiled from frozen
/// source with `Executes` qualification.
fn board(cards: &[&str]) -> Board {
    Board::new(catalog(cards), "r4-library-witness")
        .step(TurnStep::PrecombatMain)
        .seed(SEED)
}

/// The witness catalog with `cards` added; see [`board`].
fn catalog(cards: &[&str]) -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for &raw in cards {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("frozen library witness failed: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn identity(name: &str) -> String {
    identity_in(FixtureCatalog::Witness.get(), name)
}

fn identity_in(catalog: &Catalog, name: &str) -> String {
    oracle_id(catalog, name).to_owned()
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    assert_restorable(g);
}

fn observation(g: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("missing observation for seat {seat}");
    };
    o
}

/// CR 401.2, 701.23a: at the next decision, the chooser's observation holds
/// exactly the library cards it looks at (a searcher's whole library);
/// every other seat sees no library card and no decision.
fn private_to(g: &mut Game, chooser: u8, cards: usize) {
    let d = Driver::request(g, u64::MAX);
    assert_eq!(d.player, PlayerId(chooser));
    for seat in g.live_players().into_iter().map(|player| player.0) {
        let o = observation(g, seat);
        let library = o
            .view
            .objects
            .iter()
            .filter(|object| matches!(object.zone, Zone::Library { .. }))
            .count();
        if seat == chooser {
            assert_eq!(library, cards, "chooser sees its choice");
            assert!(o.decision.is_some());
        } else {
            assert_eq!(library, 0, "seat {seat} learns no library card");
            assert!(o.decision.is_none());
        }
    }
}

/// Pass priority until the next decision that is not priority.
fn next_choice(g: &mut Game) -> Decision<Rules> {
    for _ in 0..16 {
        let d = Driver::request(g, 1);
        if d.reason != Reason::Priority {
            return d;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no choice within 16 priority passes")
}

/// The pending decision is `seat`'s `reason`; answer it with `objects`.
fn answer(g: &mut Game, seat: u8, reason: Reason<Rules>, objects: &[ObjectId]) -> Decision<Rules> {
    let d = next_choice(g);
    assert_eq!((d.player, &d.reason), (PlayerId(seat), &reason), "{d:?}");
    checked(g);
    let indices = objects
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    let response = match d.shape {
        Shape::Order { .. } => Answer::Order { order: indices },
        _ => Answer::Pick {
            picks: vec![indices],
        },
    };
    g.respond(d.player, d.id, response).unwrap();
    d
}

fn optional(g: &mut Game, seat: u8, accept: bool) {
    let d = next_choice(g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(seat), &Reason::OptionalEffect)
    );
    checked(g);
    let flag = if accept { Flag::Accept } else { Flag::Decline };
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag }).unwrap(),
    )
    .unwrap();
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
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no empty-stack priority");
}

fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}

fn shuffles(g: &Game, seat: u8) -> u64 {
    g.state.rules.match_state.as_ref().unwrap().library_shuffles[usize::from(seat)]
}

fn objects(g: &Game, ids: &[u32]) -> Vec<ObjectId> {
    ids.iter().map(|id| Driver::object(g, *id)).collect()
}

pub(super) fn search_progress(frame: &Frame) -> Value {
    let mut encoded = serde_json::to_value(frame).unwrap();
    encoded["task"]["stage"]["search"].take()
}

pub(super) fn forge_search(g: &mut Game, edit: impl FnOnce(&mut Value)) {
    let mut encoded = serde_json::to_value(&g.state.rules.frame).unwrap();
    let search = &mut encoded["task"]["stage"]["search"];
    assert!(search.is_object(), "{search:?}");
    edit(search);
    g.state.rules.frame = serde_json::from_value(encoded).unwrap();
}

/// Use the normal encoder so restore reaches choice validation with a valid hash.
fn reject_forged_search_found(g: &Game, ids: &[u32]) {
    let mut forged = g.fork();
    forge_search(&mut forged, |search| {
        assert_eq!(search["phase"]["phase"], "pick");
        search["phase"]["found"] = json!(objects(g, ids));
    });
    let snapshot = forged.snapshot().unwrap();
    let Err(error) = Game::restore(g.prepared.as_ref().clone(), &snapshot) else {
        panic!("restored a forged partial search");
    };
    assert_eq!(error, "snapshot search continuation invariant");
}

/// Rampant Growth: "Search your library for a basic land card, put that card
/// onto the battlefield tapped, then shuffle." Only basic lands are offered;
/// finding none is allowed and the library is still shuffled (CR 701.23b).
#[test]
fn rampant_growth_offers_basic_lands_and_always_shuffles() {
    for find in [true, false] {
        let prepared = board(&[RAMPANT_GROWTH])
            .permanent_or_hand("Rampant Growth", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Plains", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        let lands = objects(&g, &[4, 6]);
        let d = next_choice(&mut g);
        assert_eq!(d.reason, Reason::SearchLibrary);
        let offered: Vec<_> = d
            .candidates
            .iter()
            .map(|c| match c {
                Candidate::Object { object } => *object,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(offered, lands);
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}")
        };
        assert_eq!((slots[0].min, slots[0].max), (0, 1));
        // CR 701.23a: the searcher looks at every card, not only matches.
        private_to(&mut g, 0, 4);
        // Candidates follow object order and view rows handle order (handles
        // are minted in object order); neither follows library position.
        assert!(offered.windows(2).all(|w| w[0] < w[1]));
        let rows: Vec<_> = observation(&g, 0)
            .view
            .objects
            .into_iter()
            .filter(|o| matches!(o.zone, Zone::Library { .. }))
            .map(|o| o.handle.0)
            .collect();
        assert_eq!(rows.len(), 4);
        assert!(rows.windows(2).all(|w| w[0] < w[1]));
        let island = lands[0];
        answer(
            &mut g,
            0,
            Reason::SearchLibrary,
            &if find { vec![island] } else { vec![] },
        );
        settle(&mut g);
        assert_eq!(shuffles(&g, 0), 1);
        assert_eq!(shuffles(&g, 1), 0);
        let island = g.current(Driver::object(&g, 4)).unwrap().clone();
        if find {
            assert_eq!(island.zone, Zone::Battlefield);
            assert!(island.tapped);
            assert_eq!(island.controller, PlayerId(0));
            assert_eq!(library(&g, 0).len(), 3);
            assert!(g.trace().occurrences().any(|row| {
                matches!(&row.proposed, ProposedEvent::Move { object, destination: Zone::Battlefield }
                    if *object == lands[0])
                    && row.actual.movement.as_ref().is_some_and(|movement| {
                        movement.successor == island.id && movement.destination == Zone::Battlefield
                    })
            }));
        } else {
            assert_eq!(island.zone, Zone::Library { owner: PlayerId(0) });
            assert_eq!(library(&g, 0).len(), 4);
        }
        // The searched library holds exactly its remaining cards.
        let mut remaining = library(&g, 0);
        remaining.sort();
        let expected: Vec<_> = [3, 4, 5, 6]
            .into_iter()
            .filter(|id| !find || *id != 4)
            .map(CardId)
            .collect();
        assert_eq!(remaining, expected);
        // The card left the choice: nobody keeps a library handle.
        for seat in 0..2 {
            assert!(
                observation(&g, seat)
                    .view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
        }
        assert_recoverable((&g).into());
    }
}

/// Demonic Tutor: "Search your library for a card, put that card into your
/// hand, then shuffle." With no stated quality one card must be found
/// (CR 701.23d); it is not revealed (CR 701.23e).
#[test]
fn demonic_tutor_must_find_one_card_and_keeps_it_hidden() {
    let prepared = board(&[DEMONIC_TUTOR])
        .permanent_or_hand("Demonic Tutor", 0, 0, true)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .library_card("Grizzly Bears", 0)
        .library_card("Island", 0)
        .library_card("Lightning Bolt", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::SearchLibrary);
    assert_eq!(d.candidates.len(), 3);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!((slots[0].min, slots[0].max), (1, 1));
    private_to(&mut g, 0, 3);
    reject_forged_search_found(&g, &[5]);
    let bolt = Driver::object(&g, 5);
    answer(&mut g, 0, Reason::SearchLibrary, &[bolt]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 5)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert!(observation(&g, 1).view.known_searched_hand.is_empty());
    assert_eq!(shuffles(&g, 0), 1);
}

/// Evolving Wilds, Terramorphic Expanse and Flooded Strand: the paid
/// sacrifice survives the source's departure; the found land enters tapped
/// for the first two and untapped for the Strand, which pays 1 life.
#[test]
fn fetch_lands_find_their_lands_after_sacrificing_themselves() {
    for (name, raw, tapped, life) in [
        ("Evolving Wilds", EVOLVING_WILDS, true, 0),
        ("Terramorphic Expanse", TERRAMORPHIC_EXPANSE, true, 0),
        ("Flooded Strand", FLOODED_STRAND, false, 1),
    ] {
        let prepared = board(&[raw])
            .permanent_or_hand(name, 0, 0, false)
            .library_card("Swamp", 0)
            .library_card("Island", 0)
            .library_card("Mountain", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let before = g.state.rules.players[0].life.clone();
        let fetch = Driver::object(&g, 0);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: fetch,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let island = Driver::object(&g, 2);
        let d = answer(&mut g, 0, Reason::SearchLibrary, &[island]);
        // The Strand finds a Plains or an Island; the others any basic land.
        assert_eq!(d.candidates.len(), if life == 1 { 1 } else { 3 });
        settle(&mut g);
        assert_eq!(
            g.zone(Driver::object(&g, 0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
        let island = g.current(Driver::object(&g, 2)).unwrap().clone();
        assert_eq!((island.zone, island.tapped), (Zone::Battlefield, tapped));
        let mut expected = before;
        expected.add(&Quantity::from(-life));
        assert_eq!(g.state.rules.players[0].life, expected);
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// Path to Exile: "Exile target creature. Its controller may search their
/// library for a basic land card, put that card onto the battlefield
/// tapped, then shuffle." The exiled creature's last-known controller makes
/// the choice and searches their own library (CR 608.2d, 608.2h).
#[test]
fn path_to_exile_offers_the_exiled_creatures_controller_a_basic_land() {
    for accept in [true, false] {
        let prepared = board(&[PATH_TO_EXILE])
            .permanent_or_hand("Path to Exile", 0, 0, true)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .library_card("Forest", 0)
            .library_card("Grizzly Bears", 1)
            .library_card("Swamp", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let target = Driver::object(&g, 2);
        Driver::cast(&mut g, CardId(0));
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[1]);
        assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
        assert_recoverable((&g).into());
        optional(&mut g, 1, accept);
        if accept {
            private_to(&mut g, 1, 2);
            let mut forged = g.fork();
            let mut frame = serde_json::to_value(&forged.state.rules.frame).unwrap();
            let task = &mut frame["task"];
            assert_eq!(task["stage"]["progress"], "search");
            task["path"] = serde_json::json!([255]);
            forged.state.rules.frame = serde_json::from_value(frame).unwrap();
            let snapshot = forged.snapshot().unwrap();
            let Err(error) = Game::restore(g.prepared.as_ref().clone(), &snapshot) else {
                panic!("restored a search at the wrong checked step");
            };
            assert_eq!(error, "invalid kernel continuation address");
            let swamp = Driver::object(&g, 5);
            answer(&mut g, 1, Reason::SearchLibrary, &[swamp]);
        }
        settle(&mut g);
        assert_eq!(g.state.rules.objects[&target.card].zone, Zone::Exile);
        let swamp = g.current(Driver::object(&g, 5)).unwrap().clone();
        if accept {
            assert_eq!(swamp.zone, Zone::Battlefield);
            assert!(swamp.tapped);
            assert_eq!(swamp.controller, PlayerId(1));
        } else {
            assert_eq!(swamp.zone, Zone::Library { owner: PlayerId(1) });
        }
        assert_eq!(shuffles(&g, 1), u64::from(accept));
        assert_eq!(shuffles(&g, 0), 0);
    }
}

/// CR 800.4a: when the exiled creature's controller leaves the game while
/// their choice waits, the choice is withdrawn and nothing is searched.
#[test]
fn path_to_exile_choice_is_withdrawn_when_its_chooser_concedes() {
    let prepared = board(&[PATH_TO_EXILE])
        .permanent_or_hand("Path to Exile", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .library_card("Swamp", 1)
        .library_card("Forest", 2)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let target = Driver::object(&g, 2);
    Driver::cast(&mut g, CardId(0));
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1]);
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(1), &Reason::OptionalEffect)
    );
    g.concede(PlayerId(1)).unwrap();
    settle(&mut g);
    assert!(!g.is_live(PlayerId(1)));
    assert_eq!(shuffles(&g, 1), 0);

    // Conceding during the search itself skips it as well.
    let prepared = board(&[PATH_TO_EXILE])
        .permanent_or_hand("Path to Exile", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .library_card("Swamp", 1)
        .library_card("Forest", 2)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let target = Driver::object(&g, 2);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1]);
    optional(&mut g, 1, true);
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::SearchLibrary);
    g.concede(PlayerId(1)).unwrap();
    settle(&mut g);
    assert_eq!(shuffles(&g, 1), 0);
}

/// CR 701.22a: the paid cast trigger partitions the controller's library.
#[test]
fn eyes_of_the_watcher_scries_only_after_the_optional_payment() {
    for pay in [false, true] {
        let mut g = Game::with_trace(
            board(&[EYES_OF_THE_WATCHER])
                .permanent_or_hand("Eyes of the Watcher", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .libraries("Forest", 3)
                .prepare(),
            TraceMode::Detailed,
        );
        let first = Driver::object(&g, 5);
        let bears = Driver::object(&g, 4);
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, bears);
        Driver::pay(&mut g, &[2]);
        assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
        assert_recoverable((&g).into());
        optional(&mut g, 0, pay);
        if pay {
            Driver::pay(&mut g, &[3]);
            assert_eq!(next_choice(&mut g).reason, TO_BOTTOM);
            private_to(&mut g, 0, 2);
            answer(&mut g, 0, TO_BOTTOM, &[first]);
        }
        settle(&mut g);
        let expected = if pay { [6, 7, 5] } else { [5, 6, 7] };
        assert_eq!(library(&g, 0), expected.map(CardId));
        assert_eq!(
            g.state.rules.objects[&bears.card].zone,
            Zone::Graveyard { owner: PlayerId(1) }
        );
        assert_recoverable((&g).into());
    }
}

/// CR 702.33d, 701.22a: the scry is conditional on the announced kicker.
#[test]
fn runic_shot_scries_only_if_kicked() {
    for kicked in [false, true] {
        let mut g = Game::with_trace(
            board(&[RUNIC_SHOT])
                .permanent_or_hand("Runic Shot", 0, 0, true)
                .permanent_or_hand("Pressure Point", 0, 0, true)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .libraries("Forest", 4)
                .prepare(),
            TraceMode::Detailed,
        );
        let bears = Driver::object(&g, 6);
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, bears);
        Driver::pay(&mut g, &[2, 3]);
        settle(&mut g);
        assert!(g.current(bears).unwrap().tapped);
        Driver::cast(&mut g, CardId(0));
        let d = next_choice(&mut g);
        assert_eq!(d.reason, Reason::AdditionalCosts);
        let picks = if kicked { vec![0] } else { vec![] };
        g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
            .unwrap();
        Driver::pick_object(&mut g, bears);
        Driver::pay(&mut g, if kicked { &[4, 5] } else { &[4] });
        let mut expected_partition_origin = None;
        if kicked {
            assert_eq!(next_choice(&mut g).reason, TO_BOTTOM);
            let Frame::Kernel { .. } = &g.state.rules.frame else {
                panic!("expected suspended partition");
            };
            let Frame::Resolve { frame } = &g.state.rules.frames[0] else {
                panic!("expected saved invocation");
            };
            let mut snapshot: serde_json::Value =
                serde_json::from_str(&g.snapshot().unwrap()).unwrap();
            let stage = &mut snapshot["state"]["frame"]["task"]["stage"];
            assert_eq!(stage["progress"], "partition_captured");
            let captured = stage["captured"].as_object_mut().unwrap();
            assert!(captured.insert("source_block".into(), 255.into()).is_none());
            // A kernel stage wraps its tagged progress in an untagged
            // enum, so serde reports the stage rather than the extra field.
            assert!(serde_json::from_value::<Snapshot>(snapshot).is_err());
            let spell = g
                .prepared
                .catalog
                .definitions
                .iter()
                .find(|d| d.name == "Runic Shot")
                .unwrap()
                .spell
                .as_ref()
                .unwrap();
            expected_partition_origin = Some((
                frame.stack_id,
                frame.cursor,
                spell.instructions[frame.cursor as usize].source_block(),
            ));
            assert_recoverable((&g).into());
            let first = Driver::object(&g, 8);
            answer(&mut g, 0, TO_BOTTOM, &[first]);
        }
        settle(&mut g);
        let mut partitions = g.trace().batches().filter(|batch| {
            batch
                .occurrences
                .iter()
                .any(|row| matches!(row.proposed, ProposedEvent::PartitionLibraryTop { .. }))
        });
        let partition_origin = partitions.next().map(|batch| match batch.cause {
            BatchCause::Instruction {
                stack_id,
                cursor,
                source_block,
                ..
            } => (stack_id, cursor, source_block),
            ref cause => panic!("unexpected partition cause {cause:?}"),
        });
        assert_eq!(partition_origin, expected_partition_origin);
        assert!(partitions.next().is_none());
        let expected = if kicked { [9, 10, 8] } else { [8, 9, 10] };
        assert_eq!(library(&g, 0), expected.map(CardId));
        assert_eq!(
            g.state.rules.objects[&bears.card].zone,
            Zone::Graveyard { owner: PlayerId(1) }
        );
    }
}

/// CR 608.2c, 701.8a: the condition controls only the second destruction.
#[test]
fn calming_verse_checks_for_an_untapped_land_after_destroying_other_enchantments() {
    for untapped in [false, true] {
        let mut setup = board(&[CALMING_VERSE, EYES_OF_THE_WATCHER])
            .permanent_or_hand("Calming Verse", 0, 0, true)
            .permanent_or_hand("Eyes of the Watcher", 0, 0, false)
            .permanent_or_hand("Eyes of the Watcher", 1, 1, false);
        for _ in 0..(4 + usize::from(untapped)) {
            setup = setup.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut g = Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[3, 4, 5, 6]);
        optional(&mut g, 0, false);
        settle(&mut g);
        assert_eq!(
            g.state.rules.objects[&CardId(2)].zone,
            Zone::Graveyard { owner: PlayerId(1) }
        );
        let own = if untapped {
            Zone::Graveyard { owner: PlayerId(0) }
        } else {
            Zone::Battlefield
        };
        assert_eq!(g.state.rules.objects[&CardId(1)].zone, own);
    }
}

/// CR 603.3d, 701.8a: the triggered ability targets before the payment offer.
#[test]
fn knight_of_the_mists_destroys_the_target_knight_if_payment_is_declined() {
    for pay in [false, true] {
        let mut g = Game::with_trace(
            board(&[KNIGHT_OF_THE_MISTS])
                .permanent_or_hand("Knight of the Mists", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .empty_libraries()
                .prepare(),
            TraceMode::Detailed,
        );
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        let d = next_choice(&mut g);
        assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
        let knight = Driver::object(&g, 0);
        g.respond(
            d.player,
            d.id,
            d.entity_targets(vec![TargetEntity::Object { object: knight }]),
        )
        .unwrap();
        assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
        assert_recoverable((&g).into());
        optional(&mut g, 0, pay);
        if pay {
            Driver::pay(&mut g, &[4]);
        }
        settle(&mut g);
        let zone = if pay {
            Zone::Battlefield
        } else {
            Zone::Graveyard { owner: PlayerId(0) }
        };
        assert_eq!(g.state.rules.objects[&knight.card].zone, zone);
        assert_recoverable((&g).into());
    }
}

/// Opt: "Scry 1. Draw a card." Bottoming the top card draws the next one.
#[test]
fn opt_scries_one_then_draws() {
    for bottom in [true, false] {
        let prepared = board(&[OPT])
            .permanent_or_hand("Opt", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Island", 0)
            .library_card("Swamp", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1]);
        let bears = Driver::object(&g, 2);
        private_to(&mut g, 0, 0);
        let d = answer(
            &mut g,
            0,
            TO_BOTTOM,
            &if bottom { vec![bears] } else { vec![] },
        );
        assert_eq!(d.candidates.len(), 1);
        settle(&mut g);
        let drawn = if bottom { 3 } else { 2 };
        assert_eq!(
            g.zone(Driver::object(&g, drawn)),
            Some(Zone::Hand { owner: PlayerId(0) })
        );
        let expected = if bottom {
            vec![CardId(4), CardId(2)]
        } else {
            vec![CardId(3), CardId(4)]
        };
        assert_eq!(library(&g, 0), expected);
        assert!(
            g.trace()
                .batches()
                .all(|batch| batch.player_losses().next().is_none())
        );
    }
}

/// Opt skips an empty scry. The failed draw is committed as a state-based
/// loss after resolution (CR 704.4, 704.5b).
#[test]
fn opt_with_an_empty_library_commits_one_failed_draw_loss() {
    let prepared = board(&[OPT])
        .permanent_or_hand("Opt", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Forest", 1)
        .library_card("Forest", 2)
        .library_card("Forest", 3)
        .empty_libraries()
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    settle(&mut game);

    let mut waves = game
        .trace()
        .batches()
        .filter(|batch| batch.player_losses().next().is_some());
    let batch = waves.next().unwrap();
    assert!(waves.next().is_none());
    assert_eq!(batch.cause, BatchCause::StateBased);
    assert!(
        batch
            .player_losses()
            .eq([(PlayerId(0), PlayerLossReason::FailedDraw)])
    );
    assert_eq!(game.live_players(), [PlayerId(1), PlayerId(2), PlayerId(3)]);
}

/// Preordain: "Scry 2, then draw a card." Each partition asks only for the
/// orders it needs; the final library is exactly the chosen order.
#[test]
fn preordain_orders_top_and_bottom_cards() {
    let setup = || {
        let prepared = board(&[PREORDAIN])
            .permanent_or_hand("Preordain", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Lightning Bolt", 0)
            .library_card("Swamp", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1]);
        g
    };
    // Both stay on top, Bolt first: Bolt is drawn, Bears remains on top.
    let mut g = setup();
    let [bears, bolt] = [Driver::object(&g, 2), Driver::object(&g, 3)];
    let d = answer(&mut g, 0, TO_BOTTOM, &[]);
    assert_eq!(d.candidates.len(), 2);
    private_to(&mut g, 0, 2);
    assert_recoverable((&g).into());
    answer(&mut g, 0, Reason::OrderLibraryTop, &[bolt, bears]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 3)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert_eq!(library(&g, 0), vec![CardId(2), CardId(4)]);

    // Both to the bottom, Bears above Bolt: the Swamp is drawn.
    let mut g = setup();
    answer(&mut g, 0, TO_BOTTOM, &[bolt, bears]);
    assert_eq!(next_choice(&mut g).reason, Reason::OrderLibraryBottom);
    private_to(&mut g, 0, 2);
    assert_recoverable((&g).into());
    answer(&mut g, 0, Reason::OrderLibraryBottom, &[bears, bolt]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert_eq!(library(&g, 0), vec![CardId(2), CardId(3)]);

    // One of each needs no order.
    let mut g = setup();
    answer(&mut g, 0, TO_BOTTOM, &[bears]);
    settle(&mut g);
    assert_eq!(library(&g, 0), vec![CardId(4), CardId(2)]);
}

/// Consider: "Surveil 1. Draw a card." The surveilled card goes to the
/// graveyard as a public move.
#[test]
fn consider_surveils_into_the_graveyard_then_draws() {
    for graveyard in [true, false] {
        let prepared = board(&[CONSIDER])
            .permanent_or_hand("Consider", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Grizzly Bears", 0)
            .library_card("Swamp", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1]);
        let bears = Driver::object(&g, 2);
        answer(
            &mut g,
            0,
            TO_GRAVEYARD,
            &if graveyard { vec![bears] } else { vec![] },
        );
        settle(&mut g);
        let bears = g.current(Driver::object(&g, 2)).unwrap().zone;
        if graveyard {
            assert_eq!(bears, Zone::Graveyard { owner: PlayerId(0) });
            assert_eq!(
                g.zone(Driver::object(&g, 3)),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
        } else {
            assert_eq!(bears, Zone::Hand { owner: PlayerId(0) });
        }
    }
}

/// Pass priority at `quantum` until the next decision that is not priority.
fn pending(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..16 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            return d;
        }
        let pass = d
            .pick_one(&Candidate::Action {
                action: Action::Pass,
            })
            .unwrap();
        g.respond(d.player, d.id, pass).unwrap();
    }
    panic!("no choice within 16 priority passes")
}

fn offered(d: &Decision<Rules>) -> Vec<ObjectId> {
    d.candidates
        .iter()
        .map(|c| match c {
            Candidate::Object { object } => *object,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn pick(g: &mut Game, d: &Decision<Rules>, objects: &[ObjectId]) {
    let picks = objects
        .iter()
        .map(|object| d.index(&Candidate::Object { object: *object }).unwrap())
        .collect();
    g.respond(d.player, d.id, Answer::Pick { picks: vec![picks] })
        .unwrap();
}

/// Cultivate, Kodama's Reach and Troop of Ponies: "Search your library for
/// up to two basic land cards, reveal those cards (them), put one onto the
/// battlefield tapped and the other into your hand, then shuffle." "One" and
/// "the other" divide the cards the search found (CR 608.2c, 701.23a): the
/// searcher picks the land that enters tapped while both revealed cards are
/// public (CR 701.20b), and the other goes to hand. A single found land
/// enters tapped with no split choice.
#[test]
fn split_basic_land_searches_put_one_found_land_onto_the_battlefield() {
    // Kodama's Reach and Troop of Ponies print the same instruction.
    catalog(&[KODAMAS_REACH, TROOP_OF_PONIES]);
    let modes = [
        TraceMode::Off,
        TraceMode::Compact,
        TraceMode::Stream,
        TraceMode::Detailed,
    ];
    for (mode, quantum, both) in modes
        .into_iter()
        .flat_map(|mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
        .flat_map(|(mode, quantum)| [true, false].map(|both| (mode, quantum, both)))
    {
        let prepared = board(&[CULTIVATE])
            .permanent_or_hand("Cultivate", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Island", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Plains", 0)
            .library_card("Forest", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3]);
        let d = pending(&mut g, quantum);
        assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
        let mut offered_lands = offered(&d);
        offered_lands.sort();
        assert_eq!(offered_lands, objects(&g, &[4, 6, 7]));
        let Shape::Pick { slots, .. } = &d.shape else {
            panic!("{d:?}")
        };
        assert_eq!((slots[0].min, slots[0].max), (0, 2));
        private_to(&mut g, 0, 4);
        assert_recoverable((&g).into());
        let found = objects(&g, if both { &[4, 6] } else { &[4] });
        pick(&mut g, &d, &found);
        assert_recoverable((&g).into());
        let (battlefield, hand) = if both {
            let d = pending(&mut g, quantum);
            assert_eq!(
                (d.player, &d.reason),
                (PlayerId(0), &Reason::SearchSplitBattlefield)
            );
            assert_eq!(offered(&d), found);
            // The other seat learns the two revealed identities, not their
            // library objects or positions.
            let o = observation(&g, 1);
            let mut revealed = vec![
                (PlayerId(0), identity("Island")),
                (PlayerId(0), identity("Plains")),
            ];
            revealed.sort();
            assert_eq!(o.view.revealed_library_cards, revealed);
            assert!(
                o.view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
            checked(&g);
            pick(&mut g, &d, &found[1..]);
            assert_recoverable((&g).into());
            (6, Some(4))
        } else {
            (4, None)
        };
        settle(&mut g);
        let land = g.current(Driver::object(&g, battlefield)).unwrap();
        assert_eq!(
            (land.zone, land.tapped, land.controller),
            (Zone::Battlefield, true, PlayerId(0))
        );
        if let Some(hand) = hand {
            assert_eq!(
                g.zone(Driver::object(&g, hand)),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
        }
        let mut remaining = library(&g, 0);
        remaining.sort();
        let expected: Vec<_> = [4, 5, 6, 7]
            .into_iter()
            .filter(|id| *id != battlefield && Some(*id) != hand)
            .map(CardId)
            .collect();
        assert_eq!(remaining, expected);
        assert_eq!((shuffles(&g, 0), shuffles(&g, 1)), (1, 0));
    }
}

/// Troop of Ponies activates the same split search after sacrificing
/// itself as a cost (CR 602.2b).
#[test]
fn troop_of_ponies_splits_its_found_lands_after_sacrificing_itself() {
    let prepared = board(&[TROOP_OF_PONIES])
        .permanent_or_hand("Troop of Ponies", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Plains", 0, 0, false)
        .library_card("Island", 0)
        .library_card("Mountain", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let troop = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: troop,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[1, 2]);
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Graveyard { owner: PlayerId(0) })
    );
    let found = objects(&g, &[3, 4]);
    answer(&mut g, 0, Reason::SearchLibrary, &found);
    answer(&mut g, 0, Reason::SearchSplitBattlefield, &found[..1]);
    settle(&mut g);
    let island = g.current(Driver::object(&g, 3)).unwrap();
    assert_eq!((island.zone, island.tapped), (Zone::Battlefield, true));
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert_eq!(shuffles(&g, 0), 1);
}

/// CR 608.2c, n, 701.24c: the resolving instant deals damage, then goes
/// back into its owner's library as part of shuffling it.
#[test]
fn beacon_of_destruction_shuffles_the_resolving_spell() {
    let prepared = board(&[BEACON_OF_DESTRUCTION])
        .permanent_or_hand("Beacon of Destruction", 0, 0, true)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .permanent_or_hand("Mountain", 0, 0, false)
        .library_card("Forest", 0)
        .library_card("Island", 0)
        .library_card("Plains", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let life = g.state.rules.players[1].life.clone();
    Driver::cast(&mut g, CardId(0));
    let target = Driver::request(&mut g, 1);
    let answer = target
        .pick_one(&Candidate::Player {
            player: PlayerId(1),
        })
        .unwrap();
    g.respond(target.player, target.id, answer).unwrap();
    Driver::pay(&mut g, &[1, 2, 3, 4, 5]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 0)),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    let mut expected = life;
    expected.subtract(&Quantity::from(5));
    assert_eq!(g.state.rules.players[1].life, expected);
    assert_eq!(shuffles(&g, 0), 1);
    assert_eq!(shuffles(&g, 1), 0);
}

/// Oblation: "The owner of target nonland permanent shuffles it into their
/// library, then draws two cards." "It" binds the target permanent, not its
/// owner (CR 608.2c), but the draw's subject is the owner left unprinted, so
/// Oblation still rejects whole at that recipient.
#[test]
fn oblation_rejects_its_unprinted_draw_recipient() {
    crate::account_rejects(OBLATION, "account:printed:recipient:/effects/0/steps/1");
}

/// CR 601.2c, 608.2b, 701.24c: the declared target is chosen at
/// announcement, and its owner shuffles only if it remains legal.
#[test]
fn declared_permanent_shuffles_into_owners_library() {
    for (name, raw) in [
        ("Deglamer", record!("049d2e18-8fa9-44d9-8618-f675592cb624")),
        (
            "Unravel the Aether",
            record!("128e0bd1-ed1d-4f53-8dae-83ee95f6fa2a"),
        ),
    ] {
        for removed in [false, true] {
            let prepared = board(&[raw, NATURAL_OBSOLESCENCE])
                .permanent_or_hand(name, 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Sol Ring", 1, 0, false)
                .permanent_or_hand("Grizzly Bears", 0, 0, false)
                .permanent_or_hand("Natural Obsolescence", 0, 0, true)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .library_card("Island", 1)
                .empty_libraries()
                .prepare();
            let mut g = Game::with_trace(prepared, TraceMode::Detailed);
            Driver::cast(&mut g, CardId(0));
            let target = Driver::object(&g, 3);
            let d = Driver::request(&mut g, u64::MAX);
            assert_eq!(d.candidates, [Candidate::Object { object: target }]);
            checked(&g);
            Driver::pick_object(&mut g, target);
            Driver::pay(&mut g, &[1, 2]);
            if removed {
                Driver::cast(&mut g, CardId(5));
                Driver::pick_object(&mut g, target);
                Driver::pay(&mut g, &[6, 7]);
            }
            settle(&mut g);
            assert!(library(&g, 1).contains(&CardId(3)));
            assert_eq!(shuffles(&g, 0), 0);
            assert_eq!(shuffles(&g, 1), u64::from(!removed));
            assert_recoverable((&g).into());
        }
    }
}

/// CR 400.3, 401.4: bottom placement keeps the rest of the owner's
/// library in its existing order and consumes no shuffle stream.
#[test]
fn natural_obsolescence_puts_only_the_target_on_the_owners_bottom() {
    let prepared = board(&[NATURAL_OBSOLESCENCE])
        .permanent_or_hand("Natural Obsolescence", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Sol Ring", 1, 0, false)
        .library_card("Island", 1)
        .library_card("Plains", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let target = Driver::object(&g, 3);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1, 2]);
    let mut expected = library(&g, 1);
    expected.push(CardId(3));
    settle(&mut g);
    assert_eq!(library(&g, 1), expected);
    assert_eq!(shuffles(&g, 1), 0);
    assert!(
        observation(&g, 0)
            .view
            .objects
            .iter()
            .all(|o| o.zone != Zone::Library { owner: PlayerId(1) })
    );
}

/// CR 401.2, 401.4, 701.20e: the entire selection and ordering are private
/// and do not publish hand identities or the bottom order.
#[test]
fn private_top_selection_replays_and_hides_bottom_order() {
    for (name, raw, size) in [("Anticipate", ANTICIPATE, 3), ("Impulse", IMPULSE, 4)] {
        let mut worlds = Vec::new();
        for reverse in [false, true] {
            let prepared = board(&[raw])
                .permanent_or_hand(name, 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .library_card("Island", 0)
                .library_card("Grizzly Bears", 0)
                .library_card("Forest", 0)
                .library_card("Lightning Bolt", 0)
                .library_card("Plains", 0)
                .library_card("Forest", 1)
                .empty_libraries()
                .prepare();
            let mut g = Game::with_trace(prepared, TraceMode::Detailed);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[1, 2]);
            assert_eq!(next_choice(&mut g).reason, Reason::ChooseInspected);
            private_to(&mut g, 0, size);
            checked(&g);
            assert_recoverable((&g).into());
            let original = library(&g, 0);
            let hand = Driver::object(&g, original[1].0);
            answer(&mut g, 0, Reason::ChooseInspected, &[hand]);
            assert_eq!(next_choice(&mut g).reason, Reason::OrderLibraryBottom);
            // CR 608.2c: the chosen card is already in the hand; the
            // chooser orders the rest it still sees.
            private_to(&mut g, 0, size - 1);
            let order_wait = observation(&g, 1);
            checked(&g);
            assert_recoverable((&g).into());
            let mut bottom: Vec<_> = original[..size]
                .iter()
                .filter(|c| **c != hand.card)
                .copied()
                .collect();
            if reverse {
                bottom.reverse();
            }
            let ordered = objects(&g, &bottom.iter().map(|c| c.0).collect::<Vec<_>>());
            answer(&mut g, 0, Reason::OrderLibraryBottom, &ordered);
            settle(&mut g);
            assert_eq!(
                g.zone(Driver::object(&g, hand.card.0)),
                Some(Zone::Hand { owner: PlayerId(0) })
            );
            assert!(observation(&g, 1).view.known_searched_hand.is_empty());
            assert_eq!(
                library(&g, 0),
                [&original[size..], bottom.as_slice()].concat()
            );
            assert_eq!(shuffles(&g, 0), 0);
            worlds.push((order_wait, opponent_tensors(&mut g)));
        }
        assert!(worlds[0] == worlds[1], "private bottom order leaked");
    }
}

/// CR 608.2c, 903.9b: a short prefix still yields its one available
/// choice; the owner can send their commander to command instead of hand.
#[test]
fn private_top_selection_of_a_commander_from_a_short_library() {
    let prepared = board(&[ANTICIPATE])
        .permanent_or_hand("Anticipate", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Isamaru, Hound of Konda", 0)
        .library_card("Forest", 0)
        .library_card("Forest", 1)
        .commander(CardId(3))
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let commander = Driver::object(&g, 3);
    answer(&mut g, 0, Reason::ChooseInspected, &[commander]);
    let d = next_choice(&mut g);
    assert!(matches!(
        d.reason,
        Reason::CommanderReturn {
            destination: Zone::Hand { owner: PlayerId(0) },
            ..
        }
    ));
    private_to(&mut g, 0, 2);
    checked(&g);
    assert_recoverable((&g).into());
    let response = d
        .pick_one(&Candidate::Flag {
            flag: Flag::CommandZone,
        })
        .unwrap();
    g.respond(d.player, d.id, response).unwrap();
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 3)),
        Some(Zone::Command { owner: PlayerId(0) })
    );
    assert_eq!(library(&g, 0), vec![CardId(4)]);
}

/// CR 800.4a: the captured library leaves with its chooser. Even a
/// commander answer already accepted at the boundary cannot move its card.
#[test]
fn private_top_selection_discards_pending_redirect_on_departure() {
    let prepared = board(&[ANTICIPATE])
        .permanent_or_hand("Anticipate", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Isamaru, Hound of Konda", 0)
        .library_card("Forest", 0)
        .library_card("Forest", 1)
        .library_card("Forest", 2)
        .commander(CardId(3))
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let commander = Driver::object(&g, 3);
    answer(&mut g, 0, Reason::ChooseInspected, &[commander]);
    let d = next_choice(&mut g);
    assert!(matches!(d.reason, Reason::CommanderReturn { .. }));
    let response = d
        .pick_one(&Candidate::Flag {
            flag: Flag::CommandZone,
        })
        .unwrap();
    g.respond(d.player, d.id, response).unwrap();
    g.concede(PlayerId(0)).unwrap();
    assert_recoverable((&g).into());
    for _ in 0..64 {
        if !g.is_live(PlayerId(0)) {
            break;
        }
        let _ = g.advance(Budget::new(1));
    }
    assert!(!g.is_live(PlayerId(0)));
    assert_recoverable((&g).into());
    settle(&mut g);
    assert!(g.current(commander).is_err());
    assert!(
        !g.trace()
            .occurrences()
            .any(|record| matches!(record.proposed,
                ProposedEvent::Move { object, .. } if object == commander
            ))
    );
}

/// The chooser's library objects in their observation, in published order.
fn library_view(g: &Game, seat: u8) -> Vec<String> {
    observation(g, seat)
        .view
        .objects
        .iter()
        .filter(|o| matches!(o.zone, Zone::Library { .. }))
        .map(|o| o.oracle_id.clone())
        .collect()
}

/// CR 701.23a, b: with no matching card the searcher still looks at the
/// whole library and finds nothing; the library is still shuffled.
#[test]
fn rampant_growth_inspects_a_library_without_basic_lands() {
    let prepared = board(&[RAMPANT_GROWTH])
        .permanent_or_hand("Rampant Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Lightning Bolt", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let d = next_choice(&mut g);
    assert_eq!((d.player, &d.reason), (PlayerId(0), &Reason::SearchLibrary));
    assert!(d.candidates.is_empty());
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!((slots[0].min, slots[0].max), (0, 0));
    private_to(&mut g, 0, 2);
    // Object order, never library order.
    let mut seen = library_view(&g, 0);
    seen.sort();
    let mut expected = ["Lightning Bolt", "Grizzly Bears"].map(identity).to_vec();
    expected.sort();
    assert_eq!(seen, expected);
    answer(&mut g, 0, Reason::SearchLibrary, &[]);
    settle(&mut g);
    assert_eq!(shuffles(&g, 0), 1);
    assert_eq!(library(&g, 0).len(), 2);
}

/// Demonic Tutor finding its owner's commander: CR 903.9b offers the command
/// zone instead of the hand, then the library is shuffled. Both answers
/// validate, round-trip and replay.
#[test]
fn demonic_tutor_finding_a_commander_offers_the_command_zone() {
    for to_command in [true, false] {
        let prepared = board(&[DEMONIC_TUTOR])
            .permanent_or_hand("Demonic Tutor", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .library_card("Isamaru, Hound of Konda", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Forest", 1)
            .commander(CardId(3))
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        let isamaru = Driver::object(&g, 3);
        answer(&mut g, 0, Reason::SearchLibrary, &[isamaru]);
        let d = next_choice(&mut g);
        assert_eq!(d.player, PlayerId(0));
        assert!(
            matches!(&d.reason, Reason::CommanderReturn { destination, .. }
                if *destination == Zone::Hand { owner: PlayerId(0) }),
            "{d:?}"
        );
        checked(&g);
        assert_recoverable((&g).into());
        let flag = if to_command {
            Flag::CommandZone
        } else {
            Flag::Destination
        };
        g.respond(
            d.player,
            d.id,
            d.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        settle(&mut g);
        let zone = g.state.rules.objects[&CardId(3)].zone;
        if to_command {
            assert_eq!(zone, Zone::Command { owner: PlayerId(0) });
        } else {
            assert_eq!(zone, Zone::Hand { owner: PlayerId(0) });
        }
        assert_eq!(library(&g, 0), vec![CardId(4)]);
        assert_eq!(shuffles(&g, 0), 1);
    }
}

const SPHERE: &[&str] = &[ARMILLARY_SPHERE];

/// Armillary Sphere: "Search your library for up to two basic land cards,
/// reveal them, put them into your hand, then shuffle."
fn sphere_board() -> Board {
    board(SPHERE)
        .permanent_or_hand("Armillary Sphere", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, true)
        .library_card("Forest", 0)
        .library_card("Island", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 1)
}

/// Activate the Sphere and find `found` (card ids), resolving to an empty
/// stack with seat 0 holding priority.
fn sphere(found: &[u32]) -> Game {
    let mut g = Game::with_trace(
        sphere_board().empty_libraries().prepare(),
        TraceMode::Detailed,
    );
    let sphere = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: sphere,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[1, 2]);
    let found = objects(&g, found);
    answer(&mut g, 0, Reason::SearchLibrary, &found);
    settle(&mut g);
    g
}

/// Seat 1's permitted view and its encoded observation tensors, at seat 1's
/// next priority after seat 0 passes.
fn opponent_tensors(g: &mut Game) -> (String, mtg_observe::Row) {
    Driver::pass(g);
    assert_eq!(Driver::request(g, u64::MAX).player, PlayerId(1));
    let o = observation(g, 1);
    let d = o.decision.as_ref().expect("seat 1 decides");
    let catalog = mtg_observe::catalog::ObservationCatalog::new(g.prepared.catalog.clone());
    let mtg_observe::action::Step::Choose(choices) =
        mtg_observe::action::Composer::compose(d, &[], None).unwrap()
    else {
        panic!("seat 1 has a choice")
    };
    let row = mtg_observe::encode(&catalog, &o, 0, &choices, false).unwrap();
    (serde_json::to_string(&o.view).unwrap(), row)
}

/// CR 701.23e: the found cards are revealed in the library, before they
/// move to the hand, and each seat keeps a count of the revealed identities.
#[test]
fn armillary_sphere_reveals_found_lands_before_they_move() {
    let g = sphere(&[4, 5]);
    assert_recoverable((&g).into());
    let revealed = g.trace().occurrences()
        .position(|e| {
            matches!(e, OccurrenceResult {
            proposed: ProposedEvent::RevealFound { .. },
            actual: EventFacts { objects, .. },
            ..
        }
                if objects.iter().all(|o| o.incarnation == 0 && matches!(o.card, CardId(4) | CardId(5))))
        })
        .expect("found lands revealed in the library");
    let moved = g
        .trace()
        .occurrences()
        .position(|e| {
            matches!(e, OccurrenceResult { actual: EventFacts { movement: Some(movement), .. }, .. }
                if movement.previous.card == CardId(4)
                    && movement.destination == Zone::Hand { owner: PlayerId(0) })
        })
        .expect("found land moved");
    assert!(revealed < moved);
    let mut known = ["Forest", "Island"]
        .map(|n| (PlayerId(0), identity(n)))
        .to_vec();
    known.sort();
    for seat in 0..2 {
        assert_eq!(observation(&g, seat).view.known_searched_hand, known);
    }
    assert_eq!(shuffles(&g, 0), 1);
}

#[test]
fn armillary_sphere_does_not_publish_the_searched_library_order() {
    let [mut left, mut right] = [
        (["Forest", "Island"], [3, 4]),
        (["Island", "Forest"], [4, 3]),
    ]
    .map(|(library, found)| {
        let mut fixture = board(SPHERE)
            .permanent_or_hand("Armillary Sphere", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false);
        for name in library {
            fixture = fixture.library_card(name, 0);
        }
        let mut game = Game::new(
            fixture
                .library_card("Grizzly Bears", 0)
                .empty_libraries()
                .prepare(),
        );
        let source = Driver::object(&game, 0);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object: source,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut game, &[1, 2]);
        assert_eq!(next_choice(&mut game).reason, Reason::SearchLibrary);
        (game, found)
    });
    let compare = |left: &Game, right: &Game| {
        for seat in 0..2 {
            assert_eq!(observation(left, seat), observation(right, seat));
        }
    };
    compare(&left.0, &right.0);
    for (game, ids) in [&mut left, &mut right] {
        let found = objects(game, ids);
        answer(game, 0, Reason::SearchLibrary, &found);
        settle(game);
        assert_eq!(observation(game, 1).view.known_searched_hand.len(), 2);
        assert_recoverable((&*game).into());
    }
    compare(&left.0, &right.0);
}

#[test]
fn scry_preserves_the_choosers_order_without_disclosing_it() {
    let make = |physical: [&str; 2], reverse: bool| {
        let mut prepared = board(&[CRYSTAL_BALL])
            .permanent_or_hand("Crystal Ball", 0, 0, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .library_card(physical[0], 0)
            .library_card(physical[1], 0)
            .empty_libraries()
            .prepare();
        if reverse {
            let mut config = prepared.config.clone();
            config
                .initial
                .libraries
                .get_mut(&PlayerId(0))
                .unwrap()
                .reverse();
            prepared = witness_scenario((*prepared.catalog).clone(), config);
        }
        let mut game = Game::new(prepared);
        let object = Driver::object(&game, 0);
        Driver::action(
            &mut game,
            Action::ActivateAbility {
                object,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        Driver::pay(&mut game, &[1]);
        assert_eq!(next_choice(&mut game).reason, TO_BOTTOM);
        game
    };
    let mut left = make(["Forest", "Island"], false);
    let mut swapped_ids = make(["Island", "Forest"], true);
    let mut swapped_order = make(["Island", "Forest"], false);
    assert_eq!(observation(&left, 0), observation(&swapped_ids, 0));
    assert_ne!(observation(&left, 0), observation(&swapped_order, 0));
    let labels = |game: &Game| {
        observation(game, 0)
            .decision_context
            .unwrap()
            .candidates
            .into_iter()
            .map(|row| row.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(&left), ["Forest", "Island"]);
    assert_eq!(labels(&swapped_order), ["Island", "Forest"]);
    for seat in 1..4 {
        assert_eq!(observation(&left, seat), observation(&swapped_order, seat));
    }
    for game in [&mut left, &mut swapped_ids, &mut swapped_order] {
        let chosen = game.state.rules.libraries[&PlayerId(0)][0];
        answer(game, 0, TO_BOTTOM, &[game.object_id(chosen).unwrap()]);
        settle(game);
        assert_eq!(game.state.rules.libraries[&PlayerId(0)][1], chosen);
    }
    assert_eq!(observation(&left, 0), observation(&swapped_ids, 0));
    for seat in 1..4 {
        assert_eq!(observation(&left, seat), observation(&swapped_order, seat));
    }
}

/// CR 400.2, 701.23e: revealed hand knowledge counts identities, not
/// copies. Playing the hidden Forest or the revealed one leaves seat 1 the
/// same permitted view and the same encoded observation, while revealing a
/// different land is distinguishable in both.
#[test]
fn revealed_hand_knowledge_never_identifies_a_copy() {
    let mut played = vec![];
    for land in [3, 4] {
        let mut g = sphere(&[4]);
        let forest = identity("Forest");
        assert_eq!(
            observation(&g, 1).view.known_searched_hand,
            vec![(PlayerId(0), forest)]
        );
        let object = Driver::object(&g, land);
        Driver::action(&mut g, Action::PlayLand { object });
        assert_eq!(Driver::request(&mut g, u64::MAX).player, PlayerId(0));
        assert_eq!(g.state.rules.objects[&object.card].zone, Zone::Battlefield);
        checked(&g);
        assert!(observation(&g, 1).view.known_searched_hand.is_empty());
        played.push(opponent_tensors(&mut g));
    }
    assert_eq!(played[0].0, played[1].0, "permitted views differ");
    assert!(played[0].1 == played[1].1, "observation tensors differ");

    let mut forest = sphere(&[4]);
    let mut island = sphere(&[5]);
    let forest = opponent_tensors(&mut forest);
    let island = opponent_tensors(&mut island);
    assert_ne!(forest.0, island.0);
    assert!(forest.1 != island.1, "revealed identities are encoded");
}

/// CR 701.22d, 701.25d: a positive scry or surveil of an empty library is
/// still that event, with no choice and nothing moved.
#[test]
fn looks_at_an_empty_library_are_still_events() {
    for (name, raw, mana) in [
        ("Crystal Ball", CRYSTAL_BALL, true),
        ("Sinister Starfish", SINISTER_STARFISH, false),
    ] {
        let prepared = board(&[raw])
            .permanent_or_hand(name, 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let source = Driver::object(&g, 0);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: source,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        if mana {
            Driver::pay(&mut g, &[1]);
        }
        settle(&mut g);
        let looks = g
            .trace()
            .occurrences()
            .filter(|e| match e {
                OccurrenceResult {
                    proposed:
                        ProposedEvent::PartitionLibraryTop {
                            destination: LibraryPartitionDestination::Bottom,
                            ..
                        },
                    actual:
                        EventFacts {
                            player: Some(player),
                            library: Some(LibraryChange { top, bottom, .. }),
                            ..
                        },
                    ..
                } => *player == PlayerId(0) && top.is_empty() && bottom.is_empty(),
                OccurrenceResult {
                    proposed:
                        ProposedEvent::PartitionLibraryTop {
                            destination: LibraryPartitionDestination::Graveyard,
                            ..
                        },
                    actual:
                        EventFacts {
                            movements,
                            player: Some(player),
                            library: Some(LibraryChange { top, .. }),
                            ..
                        },
                    ..
                } => *player == PlayerId(0) && top.is_empty() && movements.is_empty(),
                _ => false,
            })
            .count();
        assert_eq!(looks, 1, "{name}");
    }
}

/// `validate_state` rejects a departed chooser's choice of another verb, a
/// saved search table whose unselected candidates changed, and a seeded
/// board without its randomness.
#[test]
fn library_state_rejects_forged_choices_and_lost_randomness() {
    // A departed searcher's choice must still be the search's own variant.
    let prepared = board(&[PATH_TO_EXILE])
        .permanent_or_hand("Path to Exile", 0, 0, true)
        .permanent_or_hand("Plains", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 1, 1, false)
        .library_card("Swamp", 1)
        .library_card("Forest", 2)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    let target = Driver::object(&g, 2);
    Driver::pick_object(&mut g, target);
    Driver::pay(&mut g, &[1]);
    optional(&mut g, 1, true);
    assert_eq!(next_choice(&mut g).reason, Reason::SearchLibrary);
    g.concede(PlayerId(1)).unwrap();
    assert_eq!(
        search_progress(&g.state.rules.frame)["phase"]["phase"],
        "pick"
    );
    let split = json!({
        "phase": "split",
        "found": [Driver::object(&g, 3), Driver::object(&g, 4)],
    });
    // Queued concession, then after the departure itself.
    forged_choice_rejected(&mut g, &split, "queued forged choice variant");
    through_departure(&mut g, 1);
    forged_choice_rejected(&mut g, &split, "departed forged choice variant");

    // A saved search answer keeps its whole offered table.
    let prepared = board(&[RAMPANT_GROWTH])
        .permanent_or_hand("Rampant Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Island", 0)
        .library_card("Plains", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let d = next_choice(&mut g);
    let island = Candidate::Object {
        object: Driver::object(&g, 3),
    };
    let picked = d.index(&island).unwrap();
    g.respond(
        d.player,
        d.id,
        Answer::Pick {
            picks: vec![vec![picked]],
        },
    )
    .unwrap();
    g.validate_state().unwrap();
    let pending = g.state.rules.pending.clone();
    let hidden = Driver::object(&g, 5);
    let forged = g.state.rules.pending.as_mut().unwrap();
    let unselected = forged
        .decision
        .candidates
        .iter()
        .position(|c| *c != island)
        .unwrap();
    // Seat 1's hidden library card in place of the unselected Plains.
    forged.decision.candidates[unselected] = Candidate::Object { object: hidden };
    assert!(g.validate_state().is_err(), "forged unselected candidate");
    g.state.rules.pending = pending;
    g.validate_state().unwrap();

    // A seeded board's shuffles need its match randomness.
    g.state.rules.match_state = None;
    assert!(g.validate_state().is_err(), "seed without randomness");
}

/// Advance one rules step at a time until `seat` has left; its library
/// choice is still the suspended frame.
fn through_departure(g: &mut Game, seat: u8) {
    let suspended = std::mem::discriminant(&g.state.rules.frame);
    for _ in 0..64 {
        if !g.is_live(PlayerId(seat)) {
            assert_eq!(std::mem::discriminant(&g.state.rules.frame), suspended);
            return;
        }
        let _ = g.advance(Budget::new(1));
    }
    panic!("seat {seat} never departed")
}

/// The current state validates; substituting another phase or answer does not.
fn forged_choice_rejected(g: &mut Game, phase: &Value, what: &str) {
    g.validate_state().unwrap();
    let original = g.state.rules.frame.clone();
    forge_search(g, |search| search["phase"] = phase.clone());
    assert!(g.validate_state().is_err(), "{what}");
    g.state.rules.frame = original;
    g.validate_state().unwrap();
}

fn entry_phase(
    found: Vec<ObjectId>,
    hosts: Vec<(ObjectId, ObjectId)>,
    paid: Vec<(ObjectId, bool)>,
    revealed: Vec<(ObjectId, Option<ObjectId>)>,
) -> Value {
    json!({
        "phase": "entry",
        "found": found,
        "answers": { "hosts": hosts, "paid": paid, "revealed": revealed },
    })
}

/// CR 701.22a, 800.4a: a departed scrier's saved `looked` cards stay
/// distinct cards of their own library within the printed amount, both
/// while the concession is queued and after the departure.
#[test]
fn departed_scry_rejects_impossible_looked_cards() {
    let prepared = board(&[OPT])
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Opt", 1, 1, true)
        .permanent_or_hand("Island", 1, 1, false)
        .library_card("Swamp", 1)
        .library_card("Island", 1)
        .library_card("Forest", 2)
        .library_card("Forest", 0)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    // Seat 0 passes to seat 1, who casts Opt at instant speed.
    Driver::pass(&mut g);
    Driver::cast(&mut g, CardId(1));
    Driver::pay(&mut g, &[2]);
    let d = next_choice(&mut g);
    assert_eq!((d.player, &d.reason), (PlayerId(1), &TO_BOTTOM));
    let [own, other_own, theirs] = [3, 4, 5].map(|id| Driver::object(&g, id));
    let cases = [
        (vec![own, own], "duplicate looked card"),
        (vec![theirs], "opponent-owned looked card"),
        (vec![own, other_own], "more than the printed amount"),
    ];
    g.concede(PlayerId(1)).unwrap();
    for (pool, what) in &cases {
        forged_partition_pool_rejected(&mut g, pool, what);
    }
    through_departure(&mut g, 1);
    for (pool, what) in &cases {
        forged_partition_pool_rejected(&mut g, pool, what);
    }
}

fn forged_partition_pool_rejected(g: &mut Game, pool: &[ObjectId], what: &str) {
    g.validate_state().unwrap();
    let original = g.state.rules.frame.clone();
    let mut forged = serde_json::to_value(&original).unwrap();
    let captured = &mut forged["task"]["stage"]["captured"];
    assert_eq!(captured["phase"]["phase"], "pick");
    captured["pool"] = serde_json::json!(pool);
    g.state.rules.frame = serde_json::from_value(forged).unwrap();
    assert!(g.validate_state().is_err(), "{what}");
    g.state.rules.frame = original;
    g.validate_state().unwrap();
}

/// CR 400.7, 701.22a: a departed scrier's scry 2 cannot have looked at two
/// incarnations of one physical card, though two is within the amount.
#[test]
fn departed_scry_two_rejects_two_incarnations_of_one_card() {
    let prepared = board(&[CRYSTAL_BALL])
        .permanent_or_hand("Grizzly Bears", 0, 0, false)
        .permanent_or_hand("Crystal Ball", 1, 1, false)
        .permanent_or_hand("Island", 1, 1, false)
        .library_card("Swamp", 1)
        .library_card("Island", 1)
        .library_card("Forest", 2)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::pass(&mut g);
    let ball = Driver::object(&g, 1);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: ball,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[2]);
    let d = next_choice(&mut g);
    assert_eq!((d.player, &d.reason), (PlayerId(1), &TO_BOTTOM));
    let swamp = Driver::object(&g, 3);
    let later = ObjectId {
        face: Default::default(),
        card: swamp.card,
        incarnation: swamp.incarnation + 1,
    };
    let pool = [swamp, later];
    let island = Driver::object(&g, 4);
    forged_partition_pool_rejected(&mut g, &[island, swamp], "reordered prefix");

    // CR 800.4a: accepting a bottom order does not settle it before a
    // queued departure. Neither remaining seat sees the private choices.
    let mut ordering = g.fork();
    answer(&mut ordering, 1, TO_BOTTOM, &[swamp, island]);
    assert_eq!(
        next_choice(&mut ordering).reason,
        Reason::OrderLibraryBottom
    );
    private_to(&mut ordering, 1, 2);
    answer(
        &mut ordering,
        1,
        Reason::OrderLibraryBottom,
        &[island, swamp],
    );
    ordering.concede(PlayerId(1)).unwrap();
    assert_recoverable((&ordering).into());
    through_departure(&mut ordering, 1);
    assert_recoverable((&ordering).into());
    settle(&mut ordering);
    assert!(ordering.trace().occurrences().all(|record| !matches!(
        record.proposed,
        ProposedEvent::PartitionLibraryTop {
            player: PlayerId(1),
            ..
        }
    )));

    g.concede(PlayerId(1)).unwrap();
    forged_partition_pool_rejected(&mut g, &pool, "queued: two incarnations of one card");
    through_departure(&mut g, 1);
    forged_partition_pool_rejected(&mut g, &pool, "departed: two incarnations of one card");
}

/// The Sphere board with two Forests on top of the library.
fn two_forest_sphere() -> Game {
    let prepared = board(SPHERE)
        .permanent_or_hand("Armillary Sphere", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Swamp", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, true)
        .library_card("Forest", 0)
        .library_card("Forest", 0)
        .library_card("Island", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let sphere = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: sphere,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pay(&mut g, &[1, 2]);
    let found = objects(&g, &[4, 5]);
    answer(&mut g, 0, Reason::SearchLibrary, &found);
    settle(&mut g);
    g
}

fn known_forests(g: &Game) -> usize {
    let forest = identity("Forest");
    g.publicly_searched_hand(PlayerId(1))
        .unwrap()
        .iter()
        .filter(|(owner, id)| *owner == PlayerId(0) && *id == forest)
        .count()
}

/// CR 400.7, 701.23e: a discard is one departure from the hand, whether
/// applied alone or inside a batch, so it consumes exactly one known copy.
#[test]
fn one_discard_consumes_one_known_copy() {
    for batch in [false, true] {
        let mut g = two_forest_sphere();
        assert_eq!(known_forests(&g), 2);
        let mut expected = g.state.rules.graveyards[0].clone();
        let discard = ProposedEvent::DiscardCard {
            object: Driver::object(&g, 4),
            player: PlayerId(0),
        };
        let group = if batch {
            EventGroup::Simultaneous {
                occurrences: vec![discard],
            }
        } else {
            EventGroup::Occurrence { proposed: discard }
        };
        g.commit_batch(BatchCause::Cleanup, group).unwrap();
        assert_eq!(known_forests(&g), 1, "batch {batch}");
        expected.push(Driver::object(&g, 4));
        assert_eq!(g.state.rules.graveyards[0], expected);
        g.validate_state().unwrap();
    }
}

/// Time of Need: "Search your library for a legendary creature card, reveal
/// it, put it into your hand, then shuffle." Seat 0 also holds a hidden
/// Isamaru.
fn time_of_need(commander: bool) -> Game {
    let mut board = board(&[TIME_OF_NEED])
        .permanent_or_hand("Time of Need", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Isamaru, Hound of Konda", 0, 0, true)
        .library_card("Isamaru, Hound of Konda", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 1);
    if commander {
        board = board.commander(CardId(4));
    }
    let mut g = Game::with_trace(board.empty_libraries().prepare(), TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let found = Driver::object(&g, 4);
    answer(&mut g, 0, Reason::SearchLibrary, &[found]);
    g
}

fn revealed_in_library(g: &Game, card: u32) -> bool {
    g.trace().occurrences().any(|e| {
        matches!(e, OccurrenceResult {
            proposed: ProposedEvent::RevealFound { .. },
            actual: EventFacts { objects, .. },
            ..
        }
            if objects.iter().any(|o| o.card == CardId(card) && o.incarnation == 0))
    })
}

/// CR 601.2i, 701.23e: an unpaid Isamaru returns to the hand it was cast
/// from, restoring the known copy its announcement consumed; casting the
/// hidden or the revealed copy leaves seat 1 the same view.
#[test]
fn reversed_cast_restores_a_known_hand_copy() {
    let mut views = vec![];
    for card in [3, 4] {
        let mut g = time_of_need(false);
        settle(&mut g);
        let isamaru = (PlayerId(0), identity("Isamaru, Hound of Konda"));
        assert_eq!(
            observation(&g, 1).view.known_searched_hand,
            vec![isamaru.clone()]
        );
        Driver::cast(&mut g, CardId(card));
        let d = Driver::request(&mut g, u64::MAX);
        assert!(observation(&g, 1).view.known_searched_hand.is_empty());
        g.respond(
            d.player,
            d.id,
            Answer::Pay {
                pay: PayAnswer::Finish {
                    undo_on_failure: true,
                },
            },
        )
        .unwrap();
        assert_eq!(Driver::request(&mut g, u64::MAX).reason, Reason::Priority);
        assert_eq!(
            g.zone(Driver::object(&g, card)),
            Some(Zone::Hand { owner: PlayerId(0) })
        );
        assert_eq!(observation(&g, 1).view.known_searched_hand, vec![isamaru]);
        checked(&g);
        views.push(serde_json::to_string(&observation(&g, 1).view).unwrap());
    }
    assert_eq!(views[0], views[1]);
}

/// CR 701.23e, 903.9b: Time of Need reveals the found commander while it is
/// still in the library, before its owner chooses a zone; conceding at
/// that prompt cannot skip the reveal.
#[test]
fn time_of_need_reveals_a_commander_before_its_zone_choice() {
    for concede in [false, true] {
        let mut g = time_of_need(true);
        let d = next_choice(&mut g);
        assert!(matches!(d.reason, Reason::CommanderReturn { .. }), "{d:?}");
        assert!(revealed_in_library(&g, 4));
        checked(&g);
        assert_recoverable((&g).into());
        let reveal_cause = g
            .trace()
            .batches()
            .find(|batch| {
                batch
                    .occurrences
                    .iter()
                    .any(|row| matches!(row.proposed, ProposedEvent::RevealFound { .. }))
            })
            .unwrap()
            .cause
            .clone();
        if concede {
            g.concede(PlayerId(0)).unwrap();
            for _ in 0..64 {
                if let Advance::AwaitingDecision(_) = g.advance(Budget::new(1)) {
                    break;
                }
            }
            assert!(!g.is_live(PlayerId(0)));
            g.validate_state().unwrap();
        } else {
            g.respond(
                d.player,
                d.id,
                d.pick_one(&Candidate::Flag {
                    flag: Flag::Destination,
                })
                .unwrap(),
            )
            .unwrap();
            settle(&mut g);
            assert_eq!(
                g.state.rules.objects[&CardId(4)].zone,
                Zone::Hand { owner: PlayerId(0) }
            );
            let returned = g.trace().batches().find(|batch| batch.occurrences.iter().any(|row| {
                matches!(&row.actual.movement, Some(movement) if movement.previous.card == CardId(4))
            })).expect("found commander moved");
            assert_eq!(returned.cause, reveal_cause);
        }
        let reveals = g
            .trace()
            .occurrences()
            .filter(|e| {
                matches!(
                    e,
                    OccurrenceResult {
                        proposed: ProposedEvent::RevealFound { .. },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(reveals, 1);
    }
}

/// CR 701.23e: a printed reveal of cards bound for the battlefield happens
/// in the library too; nothing stays counted in a hand. Rampant Growth's IR
/// is edited to reveal (no frozen card prints this; the cell admits it).
#[test]
fn a_revealed_search_onto_the_battlefield_reveals_in_the_library() {
    let mut catalog = catalog(&[RAMPANT_GROWTH]);
    let growth = identity_in(&catalog, "Rampant Growth");
    let definition = catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == growth)
        .unwrap();
    let mut value = serde_json::to_value(&*definition).unwrap();
    fn reveal(value: &mut serde_json::Value) -> usize {
        match value {
            serde_json::Value::Object(fields) => {
                let here = match fields.get_mut("search") {
                    Some(serde_json::Value::Object(search)) if search.contains_key("to") => {
                        search.insert("reveal".into(), true.into());
                        1
                    }
                    _ => 0,
                };
                here + fields.values_mut().map(reveal).sum::<usize>()
            }
            serde_json::Value::Array(items) => items.iter_mut().map(reveal).sum(),
            _ => 0,
        }
    }
    assert_eq!(reveal(&mut value), 1);
    *definition = serde_json::from_value(value).unwrap();
    let prepared = Board::new(catalog, "r4-library-witness")
        .step(TurnStep::PrecombatMain)
        .seed(SEED)
        .permanent_or_hand("Rampant Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Island", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let island = Driver::object(&g, 3);
    answer(&mut g, 0, Reason::SearchLibrary, &[island]);
    settle(&mut g);
    assert!(revealed_in_library(&g, 3));
    let reveal = g
        .trace()
        .occurrences()
        .position(|e| {
            matches!(
                e,
                OccurrenceResult {
                    proposed: ProposedEvent::RevealFound { .. },
                    ..
                }
            )
        })
        .unwrap();
    let entry = g
        .trace()
        .occurrences()
        .position(|e| {
            matches!(e, OccurrenceResult { actual: EventFacts { movement: Some(movement), .. }, .. }
            if movement.previous == island && movement.destination == Zone::Battlefield)
        })
        .unwrap();
    assert!(reveal < entry);
    assert!(observation(&g, 1).view.known_searched_hand.is_empty());
}

/// CR 903.9b: once the owner answered the found commander's zone choice,
/// the saved flag rows cannot be swapped to change what that answer means.
#[test]
fn search_commander_choice_keeps_its_saved_flag_rows() {
    let mut g = time_of_need(true);
    let d = next_choice(&mut g);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag {
            flag: Flag::Destination,
        })
        .unwrap(),
    )
    .unwrap();
    g.validate_state().unwrap();
    let pending = g.state.rules.pending.clone();
    g.state
        .rules
        .pending
        .as_mut()
        .unwrap()
        .decision
        .candidates
        .swap(0, 1);
    assert!(g.validate_state().is_err(), "swapped commander flag rows");
    g.state.rules.pending = pending;
    g.validate_state().unwrap();
}

fn life(g: &Game, seat: u8) -> Quantity {
    g.state.rules.players[usize::from(seat)].life.clone()
}

fn minus(mut life: Quantity, amount: i64) -> Quantity {
    life.add(&Quantity::from(-amount));
    life
}

/// Answer seat 0's pending entry life payment (CR 614.1c), checking the
/// suspended state first.
fn entry_payment(g: &mut Game, pay: bool) {
    let d = next_choice(g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::OptionalEffect),
        "{d:?}"
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert!(matches!(
        slots[0].subject.map(|i| &d.candidates[i as usize]),
        Some(Candidate::Object { .. })
    ));
    checked(g);
    assert_recoverable((&*g).into());
    let flag = if pay { Flag::Accept } else { Flag::Decline };
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag }).unwrap(),
    )
    .unwrap();
}

/// Farseek: "Search your library for a Plains, Island, Swamp, or Mountain
/// card, put it onto the battlefield tapped, then shuffle." CR 614.1c,
/// 614.12 and the shockland ruling ("If an effect puts this land onto the
/// battlefield tapped, you may pay 2 life, but it still enters tapped.",
/// Lorwyn Eclipsed release notes): Hallowed Fountain still offers its
/// payment and enters tapped either way.
#[test]
fn farseek_offers_a_shockland_payment_and_enters_it_tapped_either_way() {
    for pay in [true, false] {
        let prepared = board(&[FARSEEK, HALLOWED_FOUNTAIN])
            .permanent_or_hand("Farseek", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Hallowed Fountain", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let before = life(&g, 0);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2]);
        let fountain = Driver::object(&g, 3);
        answer(&mut g, 0, Reason::SearchLibrary, &[fountain]);
        entry_payment(&mut g, pay);
        settle(&mut g);
        let fountain = g.current(Driver::object(&g, 3)).unwrap().clone();
        assert_eq!((fountain.zone, fountain.tapped), (Zone::Battlefield, true));
        assert_eq!(life(&g, 0), minus(before, if pay { 2 } else { 0 }));
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// Flooded Strand finding Hallowed Fountain onto the battlefield untapped:
/// CR 614.1c offers 2 life; paying enters untapped, declining tapped, and
/// the search still shuffles.
#[test]
fn flooded_strand_finding_a_shockland_offers_its_life_payment() {
    for pay in [true, false] {
        let prepared = board(&[FLOODED_STRAND, HALLOWED_FOUNTAIN])
            .permanent_or_hand("Flooded Strand", 0, 0, false)
            .library_card("Hallowed Fountain", 0)
            .library_card("Island", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        let before = life(&g, 0);
        let strand = Driver::object(&g, 0);
        Driver::action(
            &mut g,
            Action::ActivateAbility {
                object: strand,
                ability: ActivatedAbilityIdentity::Printed { index: 0 },
            },
        );
        let fountain = Driver::object(&g, 1);
        answer(&mut g, 0, Reason::SearchLibrary, &[fountain]);
        // The searcher still sees the found card while deciding its entry.
        assert!(library_view(&g, 0).contains(&identity_in(
            &catalog(&[HALLOWED_FOUNTAIN]),
            "Hallowed Fountain"
        )));
        assert!(library_view(&g, 1).is_empty());
        entry_payment(&mut g, pay);
        settle(&mut g);
        let fountain = g.current(Driver::object(&g, 1)).unwrap().clone();
        assert_eq!((fountain.zone, fountain.tapped), (Zone::Battlefield, !pay));
        assert_eq!(life(&g, 0), minus(before, if pay { 3 } else { 1 }));
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// Skyshroud Claim finding Temple Garden and Breeding Pool: CR 614.12 the
/// two enter simultaneously; each payment is asked in disclosed identity order, and a
/// payment the remaining life no longer covers is not offered.
#[test]
fn skyshroud_claim_collects_each_shockland_payment_before_one_entry() {
    for (starting, answers, untapped) in [
        (40, &[true, true][..], [true, true]),
        (40, &[true, false][..], [true, false]),
        (40, &[false, true][..], [false, true]),
        // 3 life covers one payment; the second is never asked.
        (3, &[true][..], [true, false]),
    ] {
        let prepared = board(&[SKYSHROUD_CLAIM, TEMPLE_GARDEN, BREEDING_POOL])
            .life(PlayerId(0), Quantity::from(starting))
            .permanent_or_hand("Skyshroud Claim", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Temple Garden", 0)
            .library_card("Breeding Pool", 0)
            .library_card("Grizzly Bears", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        let found = objects(&g, &[5, 6]);
        answer(&mut g, 0, Reason::SearchLibrary, &found);
        for pay in answers {
            entry_payment(&mut g, *pay);
        }
        settle(&mut g);
        let paid = answers.iter().filter(|p| **p).count() as i64;
        assert_eq!(life(&g, 0), minus(Quantity::from(starting), 2 * paid));
        let mut batches = vec![];
        for (card, untapped) in [6, 5].into_iter().zip(untapped) {
            let land = g.current(Driver::object(&g, card)).unwrap().clone();
            assert_eq!((land.zone, land.tapped), (Zone::Battlefield, !untapped));
            batches.push(
                g.trace().occurrences()
                    .find(|e| matches!(e, OccurrenceResult { actual: EventFacts { movement: Some(movement), .. }, .. }
                        if movement.previous.card == CardId(card) && movement.destination == Zone::Battlefield))
                    .unwrap().id.batch,
            );
        }
        assert_eq!(batches[0], batches[1]);
        let timestamps = [5, 6].map(|card| {
            g.object_before(Driver::object(&g, card))
                .unwrap()
                .keyword_timestamp
        });
        assert_eq!(timestamps[0], timestamps[1]);
        assert!(timestamps[0].is_some());
        assert_eq!(shuffles(&g, 0), 1);
        assert_recoverable((&g).into());
    }
}

#[test]
fn searched_entry_choices_and_handles_keep_library_order_private() {
    let [mut left, mut right] = [
        (["Temple Garden", "Breeding Pool"], [5, 6]),
        (["Breeding Pool", "Temple Garden"], [6, 5]),
    ]
    .map(|(lands, found)| {
        let mut fixture = board(&[SKYSHROUD_CLAIM, TEMPLE_GARDEN, BREEDING_POOL])
            .permanent_or_hand("Skyshroud Claim", 0, 0, true);
        for _ in 0..4 {
            fixture = fixture.permanent_or_hand("Forest", 0, 0, false);
        }
        let mut game = Game::new(
            fixture
                .library_card(lands[0], 0)
                .library_card(lands[1], 0)
                .library_card("Grizzly Bears", 0)
                .empty_libraries()
                .prepare(),
        );
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1, 2, 3, 4]);
        assert_eq!(next_choice(&mut game).reason, Reason::SearchLibrary);
        (game, found)
    });
    let compare = |left: &Game, right: &Game| {
        for seat in 0..4 {
            assert_eq!(observation(left, seat), observation(right, seat));
        }
    };
    compare(&left.0, &right.0);
    for (game, ids) in [&mut left, &mut right] {
        let found = objects(game, ids);
        answer(game, 0, Reason::SearchLibrary, &found);
    }
    for pay in [true, false] {
        for game in [&mut left.0, &mut right.0] {
            assert_eq!(next_choice(game).reason, Reason::OptionalEffect);
        }
        compare(&left.0, &right.0);
        for game in [&mut left.0, &mut right.0] {
            entry_payment(game, pay);
        }
    }
    for (game, ids) in [&mut left, &mut right] {
        settle(game);
        for (object, tapped) in objects(game, ids).into_iter().zip([true, false]) {
            let row = game.current(object).unwrap();
            assert_eq!((row.zone, row.tapped), (Zone::Battlefield, tapped));
        }
    }
    compare(&left.0, &right.0);
}

/// Skyshroud Claim finding Temple Garden and Breeding Pool, the latter given
/// Gilt-Leaf Palace's entry reveal of an Elf card in place of its payment
/// (no frozen Forest land prints a reveal): CR 614.12, 701.20a. The
/// payment is asked first, then the reveal, which offers only the matching
/// hand card (Decline alone when none matches); both enter in one batch, and a reveal publishes the card.
#[test]
fn skyshroud_claim_asks_each_entry_reveal_after_the_payments() {
    use mtg_contracts::kir::{Atom, Pred, StaticEffect};
    for (hand, pay, reveal) in [
        ("Llanowar Elves", true, Some(true)),
        ("Llanowar Elves", false, Some(false)),
        // Nothing matches: still asked, with Decline alone (CR 400.2).
        ("Island", true, Some(false)),
    ] {
        let mut catalog = catalog(&[SKYSHROUD_CLAIM, TEMPLE_GARDEN, BREEDING_POOL]);
        let pool = catalog
            .definitions
            .iter_mut()
            .find(|d| d.name == "Breeding Pool")
            .unwrap();
        for ability in &mut pool.static_abilities {
            if matches!(ability.effect, StaticEffect::PayLifeOrEnterTapped { .. }) {
                ability.effect = StaticEffect::RevealOrEnterTapped {
                    filter: Pred(vec![Atom::Subtype {
                        subtype: "Elf".into(),
                    }]),
                };
            }
        }
        pool.source_labels = None;
        pool.capabilities = pool.requirements();
        let elves = identity_in(&catalog, hand);
        let prepared = Board::new(catalog, "r4-library-witness")
            .step(TurnStep::PrecombatMain)
            .seed(SEED)
            .permanent_or_hand("Skyshroud Claim", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand(hand, 0, 0, true)
            .library_card("Temple Garden", 0)
            .library_card("Breeding Pool", 0)
            .library_card("Forest", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        let [garden, pool] = [6, 7].map(|id| Driver::object(&g, id));
        let card = Driver::object(&g, 5);
        answer(&mut g, 0, Reason::SearchLibrary, &[garden, pool]);
        entry_payment(&mut g, pay);
        if let Some(reveal) = reveal {
            let d = next_choice(&mut g);
            assert_eq!(d.reason, Reason::OptionalEffect);
            assert_eq!(offered_entrant(&d), pool);
            let Shape::Pick { slots, .. } = &d.shape else {
                panic!("expected the entry reveal choice");
            };
            let mut expected = vec![&Candidate::Flag {
                flag: Flag::Decline,
            }];
            let reveal_card = Candidate::Object { object: card };
            if hand == "Llanowar Elves" {
                expected.push(&reveal_card);
            }
            assert_eq!(d.candidates.len(), expected.len() + 1);
            let allowed: Vec<_> = slots[0]
                .allowed
                .iter()
                .map(|&i| d.candidate(i).unwrap())
                .collect();
            assert_eq!(allowed, expected);
            checked(&g);
            assert_recoverable((&g).into());
            // A forged reveal of a found card, or out of order, rejects.
            assert_eq!(
                search_progress(&g.state.rules.frame)["phase"]["phase"],
                "entry"
            );
            for (revealed, what) in [
                (vec![(pool, Some(garden))], "a found card revealed"),
                (vec![(garden, Some(card))], "a payment land revealed"),
            ] {
                let forged = entry_phase(vec![pool, garden], vec![], vec![(garden, pay)], revealed);
                forged_choice_rejected(&mut g, &forged, what);
            }
            let pick = if reveal {
                Candidate::Object { object: card }
            } else {
                Candidate::Flag {
                    flag: Flag::Decline,
                }
            };
            g.respond(d.player, d.id, d.pick_one(&pick).unwrap())
                .unwrap();
        }
        settle(&mut g);
        let revealed = reveal == Some(true);
        for (id, untapped) in [(6, pay), (7, revealed)] {
            let land = g.current(Driver::object(&g, id)).unwrap().clone();
            assert_eq!((land.zone, land.tapped), (Zone::Battlefield, !untapped));
        }
        let known = observation(&g, 1).view.known_searched_hand;
        let expected: Vec<_> = revealed
            .then(|| (PlayerId(0), elves.clone()))
            .into_iter()
            .collect();
        assert_eq!(known, expected);
        assert_eq!(shuffles(&g, 0), 1);
    }
}

/// A suspended entry payment keeps its found set and asked prefix.
#[test]
fn search_entry_state_rejects_forged_entrants_and_answers() {
    let prepared = board(&[SKYSHROUD_CLAIM, TEMPLE_GARDEN, BREEDING_POOL])
        .permanent_or_hand("Skyshroud Claim", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Temple Garden", 0)
        .library_card("Breeding Pool", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let [garden, pool, theirs] = [5, 6, 7].map(|id| Driver::object(&g, id));
    answer(&mut g, 0, Reason::SearchLibrary, &[garden, pool]);
    assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
    assert_eq!(
        search_progress(&g.state.rules.frame)["phase"]["phase"],
        "entry"
    );
    let forged = |found: Vec<ObjectId>, paid: Vec<(ObjectId, bool)>| {
        entry_phase(found, vec![], paid, vec![])
    };
    for (choice, what) in [
        (
            forged(vec![garden, theirs], vec![]),
            "opponent's card found",
        ),
        (forged(vec![garden, garden], vec![]), "a card found twice"),
        (
            forged(vec![pool, garden], vec![(garden, true)]),
            "answered out of order",
        ),
        (
            forged(vec![pool, garden], vec![(pool, true), (garden, false)]),
            "nothing left to ask",
        ),
    ] {
        forged_choice_rejected(&mut g, &choice, what);
    }
}

fn claim(starting: i64) -> (Game, [ObjectId; 2]) {
    let prepared = board(&[SKYSHROUD_CLAIM, TEMPLE_GARDEN, BREEDING_POOL])
        .life(PlayerId(0), Quantity::from(starting))
        .permanent_or_hand("Skyshroud Claim", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Temple Garden", 0)
        .library_card("Breeding Pool", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2, 3, 4]);
    let found = [5, 6].map(|id| Driver::object(&g, id));
    (g, found)
}

fn offered_entrant(d: &Decision<Rules>) -> ObjectId {
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    match slots[0].subject.map(|i| &d.candidates[i as usize]) {
        Some(Candidate::Object { object }) => *object,
        other => panic!("{other:?}"),
    }
}

/// The found set is saved in disclosed identity order whatever order the
/// searcher picked it in. Breeding Pool's Oracle ID precedes Temple Garden's.
#[test]
fn search_entry_found_cards_are_in_disclosed_order() {
    let (mut g, [garden, pool]) = claim(3);
    answer(&mut g, 0, Reason::SearchLibrary, &[garden, pool]);
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::OptionalEffect);
    assert_eq!(offered_entrant(&d), pool);
    assert_eq!(
        search_progress(&g.state.rules.frame)["phase"]["found"],
        json!([pool, garden])
    );
}

/// The pending payment binds to its entrant: replacing the found set under
/// an accepted answer changes the offer, which the saved table rejects.
#[test]
fn a_pending_entry_payment_binds_to_its_entrant() {
    let (mut g, [garden, pool]) = claim(40);
    answer(&mut g, 0, Reason::SearchLibrary, &[garden, pool]);
    let d = next_choice(&mut g);
    assert_eq!(offered_entrant(&d), pool);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap(),
    )
    .unwrap();
    g.validate_state().unwrap();
    let original = g.state.rules.frame.clone();
    forge_search(&mut g, |search| search["phase"]["found"] = json!([garden]));
    assert!(
        g.validate_state().is_err(),
        "payment moved to another entrant"
    );
    g.state.rules.frame = original;
    g.validate_state().unwrap();
}

/// CR 800.4a: after the searcher departs mid-entry, its saved payments must
/// still answer the found entrants in order; skipping a payable entrant is
/// rejected both while the concession is queued and after it.
#[test]
fn departed_search_entry_rejects_skipped_payments() {
    let (mut g, [garden, pool]) = claim(40);
    answer(&mut g, 0, Reason::SearchLibrary, &[garden, pool]);
    assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
    assert_eq!(
        search_progress(&g.state.rules.frame)["phase"]["phase"],
        "entry"
    );
    let forged = entry_phase(vec![pool, garden], vec![], vec![(garden, true)], vec![]);
    let unsorted = entry_phase(vec![garden, pool], vec![], vec![], vec![]);
    g.concede(PlayerId(0)).unwrap();
    forged_choice_rejected(&mut g, &forged, "queued: skipped payable entrant");
    forged_choice_rejected(&mut g, &unsorted, "queued: unsorted found set");
    through_departure(&mut g, 0);
    forged_choice_rejected(&mut g, &forged, "departed: skipped payable entrant");
    forged_choice_rejected(&mut g, &unsorted, "departed: unsorted found set");
}

/// Zur the Enchanter attacks; seat 1 controls Grizzly Bears (card 8)
/// unless it answers with Murder on Zur instead. Returns the game at the
/// trigger's search.
fn zur(murder: bool) -> Game {
    zur_with(murder, (!murder).then_some(1))
}

/// Zur with Grizzly Bears (card 8) under `bears`.
fn zur_with(murder: bool, bears: Option<u8>) -> Game {
    zur_finding(murder, (PACIFISM, "Pacifism"), bears.as_slice())
}

/// Zur with `aura` (card 5) in its library and Grizzly Bears (cards 8 on)
/// under each seat of `bears`.
fn zur_finding(murder: bool, aura: (&str, &str), bears: &[u8]) -> Game {
    let mut board = board(&[ZUR_THE_ENCHANTER, aura.0])
        .permanent_or_hand("Zur the Enchanter", 0, 0, false)
        .permanent_or_hand("Murder", 1, 1, true)
        .permanent_or_hand("Swamp", 1, 1, false)
        .permanent_or_hand("Swamp", 1, 1, false)
        .permanent_or_hand("Swamp", 1, 1, false)
        .library_card(aura.1, 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 1);
    for &seat in bears {
        board = board.permanent_or_hand("Grizzly Bears", seat, seat, false);
    }
    let mut g = Game::with_trace(board.empty_libraries().prepare(), TraceMode::Detailed);
    let zur = Driver::object(&g, 0);
    let mut responded = !murder;
    for _ in 0..64 {
        let r = Driver::request(&mut g, u64::MAX);
        let answer = match &r.reason {
            Reason::Priority
                if !responded && r.player == PlayerId(1) && !g.state.rules.stack.is_empty() =>
            {
                responded = true;
                Driver::cast(&mut g, CardId(1));
                Driver::pick_object(&mut g, zur);
                Driver::pay(&mut g, &[2, 3, 4]);
                continue;
            }
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Attackers => r.attack(vec![(zur, PlayerId(1))]),
            Reason::OptionalEffect if r.player == PlayerId(0) => {
                r.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap()
            }
            Reason::SearchLibrary => {
                assert_eq!(g.zone(zur) == Some(Zone::Battlefield), !murder);
                return g;
            }
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("Zur's trigger never searched")
}

/// Pass to the postcombat main phase, declaring no blockers.
fn finish_combat(g: &mut Game) {
    for _ in 0..64 {
        let r = Driver::request(g, u64::MAX);
        if g.state.rules.turn.step == TurnStep::PostcombatMain {
            return;
        }
        let answer = match &r.reason {
            Reason::Priority => mtg_witness::temporary::pass(&r),
            Reason::Blockers => r.block(vec![]),
            other => panic!("unexpected decision {other:?}"),
        };
        g.respond(r.player, r.id, answer).unwrap();
    }
    panic!("combat never ended")
}

/// "Whenever Zur attacks, you may search your library for an enchantment
/// card with mana value 3 or less, put it onto the battlefield, then
/// shuffle." CR 303.4f: Pacifism, put onto the battlefield without being
/// cast, enchants a creature its controller chooses (not a target).
#[test]
fn zur_puts_pacifism_onto_a_chosen_creature() {
    let mut g = zur(false);
    let [zur, pacifism, bears] = [0, 5, 8].map(|id| Driver::object(&g, id));
    answer(&mut g, 0, Reason::SearchLibrary, &[pacifism]);
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::EntryAttachment)
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!(
        slots[0].subject.map(|i| d.candidates[i as usize].clone()),
        Some(Candidate::Object { object: pacifism })
    );
    let hosts: std::collections::BTreeSet<_> = slots[0]
        .allowed
        .iter()
        .map(|i| match &d.candidates[*i as usize] {
            Candidate::Object { object } => *object,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        hosts,
        std::collections::BTreeSet::from([zur, bears]),
        "both creatures"
    );
    assert!(library_view(&g, 1).is_empty());
    checked(&g);
    assert_recoverable((&g).into());
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: bears }).unwrap(),
    )
    .unwrap();
    finish_combat(&mut g);
    let pacifism = g.current(Driver::object(&g, 5)).unwrap().clone();
    assert_eq!(pacifism.zone, Zone::Battlefield);
    assert_eq!(pacifism.controller, PlayerId(0));
    assert_eq!(pacifism.attached_to, Some(AttachmentHost::Object(bears)));
    assert_eq!(shuffles(&g, 0), 1);
    checked(&g);
    assert_recoverable((&g).into());
}

/// CR 303.4f, 303.4e: Setessan Training, put onto the battlefield without
/// being cast, may enchant only a creature its new controller controls:
/// Zur or Zur's controller's Bears, never the opponent's Bears.
#[test]
fn zur_puts_setessan_training_only_on_a_creature_it_controls() {
    let mut g = zur_finding(false, (SETESSAN_TRAINING, "Setessan Training"), &[0, 1]);
    let [zur, training, own, foreign] = [0, 5, 8, 9].map(|id| Driver::object(&g, id));
    answer(&mut g, 0, Reason::SearchLibrary, &[training]);
    let d = next_choice(&mut g);
    assert_eq!(
        (d.player, &d.reason),
        (PlayerId(0), &Reason::EntryAttachment)
    );
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    let hosts: std::collections::BTreeSet<_> = slots[0]
        .allowed
        .iter()
        .map(|i| match &d.candidates[*i as usize] {
            Candidate::Object { object } => *object,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(hosts, std::collections::BTreeSet::from([zur, own]));
    assert!(!hosts.contains(&foreign));
    checked(&g);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: own }).unwrap(),
    )
    .unwrap();
    finish_combat(&mut g);
    let training = g.current(Driver::object(&g, 5)).unwrap().clone();
    assert_eq!(training.zone, Zone::Battlefield);
    assert_eq!(training.attached_to, Some(AttachmentHost::Object(own)));
    checked(&g);
    assert_recoverable((&g).into());
}

/// CR 303.4g: with Zur destroyed in response and no other creature,
/// Pacifism has nothing to enchant, so it stays in the library, which is
/// still shuffled.
#[test]
fn zur_leaves_pacifism_in_the_library_without_a_creature_to_enchant() {
    let mut g = zur(true);
    let pacifism = Driver::object(&g, 5);
    answer(&mut g, 0, Reason::SearchLibrary, &[pacifism]);
    finish_combat(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 5)),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    assert_eq!(shuffles(&g, 0), 1);
    checked(&g);
    assert_recoverable((&g).into());
}

/// CR 304.4, 307.4: an unrestricted search onto the battlefield (Rampant
/// Growth's IR edited to "two cards, untapped"; no printed card finds an
/// instant or sorcery for the battlefield) puts the shockland there while
/// the sorcery it found stays in the library. A sorcery on the battlefield
/// never validates.
#[test]
fn a_battlefield_search_leaves_a_found_sorcery_in_the_library() {
    let catalog = unrestricted_growth(&[HALLOWED_FOUNTAIN]);
    let prepared = Board::new(catalog, "r4-library-witness")
        .step(TurnStep::PrecombatMain)
        .seed(SEED)
        .permanent_or_hand("Rampant Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Forest", 0, 0, false)
        .library_card("Hallowed Fountain", 0)
        .library_card("Rampant Growth", 0)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 1)
        .empty_libraries()
        .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let found = objects(&g, &[3, 4]);
    let d = answer(&mut g, 0, Reason::SearchLibrary, &found);
    let Shape::Pick { slots, .. } = &d.shape else {
        panic!("{d:?}")
    };
    assert_eq!((slots[0].min, slots[0].max), (2, 2));
    entry_payment(&mut g, true);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 3)), Some(Zone::Battlefield));
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    assert_eq!(shuffles(&g, 0), 1);

    // A forged sorcery permanent: the found Rampant Growth on the battlefield.
    let sorcery = Driver::object(&g, 4);
    let object = g.state.rules.objects.get_mut(&sorcery.card).unwrap();
    object.zone = Zone::Battlefield;
    for library in g.state.rules.libraries.values_mut() {
        library.retain(|card| *card != sorcery.card);
    }
    assert!(g.validate_state().is_err(), "sorcery on the battlefield");
}

/// CR 303.4g, 800.4a: Zur is Murdered in response, and while its controller
/// chooses Pacifism's host, the only remaining creature's controller
/// concedes. No host is left, so Pacifism stays in the library and the
/// library is still shuffled; nothing faults.
#[test]
fn pacifism_stays_in_the_library_when_its_last_host_leaves_during_the_choice() {
    let mut g = zur_with(true, Some(2));
    let pacifism = Driver::object(&g, 5);
    answer(&mut g, 0, Reason::SearchLibrary, &[pacifism]);
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::EntryAttachment);
    g.concede(PlayerId(2)).unwrap();
    g.validate_state().unwrap();
    finish_combat(&mut g);
    assert!(!g.is_live(PlayerId(2)));
    assert_eq!(
        g.zone(Driver::object(&g, 5)),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    assert_eq!(shuffles(&g, 0), 1);
    checked(&g);
    assert_recoverable((&g).into());
}

/// Saved hosts name only Auras, and saved payments are only ever affordable
/// in sequence (CR 119.4), both while the searcher is in the game and after
/// it departs.
#[test]
fn search_entry_answers_name_only_auras_and_affordable_payments() {
    for (life, case) in [(40, 0), (40, 1), (3, 2)] {
        let (mut g, [garden, pool]) = claim(life);
        answer(&mut g, 0, Reason::SearchLibrary, &[garden, pool]);
        assert_eq!(next_choice(&mut g).reason, Reason::OptionalEffect);
        assert_eq!(
            search_progress(&g.state.rules.frame)["phase"]["phase"],
            "entry"
        );
        let forest = Driver::object(&g, 1);
        let entry = |hosts: Vec<(ObjectId, ObjectId)>, paid: Vec<(ObjectId, bool)>| {
            entry_phase(vec![pool, garden], hosts, paid, vec![])
        };
        let (forged, what) = match case {
            // Breeding Pool posing as an Aura, skipping its payment.
            0 => (
                entry(vec![(pool, forest)], vec![(garden, true)]),
                "non-Aura host entry skipping a payment",
            ),
            // Breeding Pool posing as an Aura beside its own payment.
            1 => (
                entry(vec![(pool, forest)], vec![(pool, true)]),
                "non-Aura host entry",
            ),
            // Two 2-life payments from 3 life.
            _ => (
                entry(vec![], vec![(pool, true), (garden, true)]),
                "unaffordable payments",
            ),
        };
        forged_choice_rejected(&mut g, &forged, what);
        g.concede(PlayerId(0)).unwrap();
        through_departure(&mut g, 0);
        forged_choice_rejected(&mut g, &forged, what);
    }
}

/// The witness catalog with `cards` and Rampant Growth's IR edited to an
/// unrestricted "two cards, untapped" search onto the battlefield, which no
/// printed card has; it reaches entry paths printed cards cannot combine.
fn unrestricted_growth(cards: &[&str]) -> Catalog {
    let mut all = vec![RAMPANT_GROWTH];
    all.extend_from_slice(cards);
    let mut catalog = catalog(&all);
    let growth = identity_in(&catalog, "Rampant Growth");
    let definition = catalog
        .definitions
        .iter_mut()
        .find(|d| d.oracle_id == growth)
        .unwrap();
    let mut value = serde_json::to_value(&*definition).unwrap();
    fn unrestrict(value: &mut serde_json::Value) -> usize {
        match value {
            serde_json::Value::Object(fields) => {
                let here = match fields.get_mut("search") {
                    Some(serde_json::Value::Object(search)) if search.contains_key("to") => {
                        search.insert("filter".into(), serde_json::json!([]));
                        search.insert(
                            "maximum".into(),
                            serde_json::json!({"amount": "fixed", "value": "2"}),
                        );
                        search["to"].as_object_mut().unwrap().remove("tapped");
                        1
                    }
                    _ => 0,
                };
                here + fields.values_mut().map(unrestrict).sum::<usize>()
            }
            serde_json::Value::Array(items) => items.iter_mut().map(unrestrict).sum(),
            _ => 0,
        }
    }
    assert_eq!(unrestrict(&mut value), 1);
    *definition = serde_json::from_value(value).unwrap();
    catalog
}

/// Rampant Growth (edited IR, see [`unrestricted_growth`]) finds Pacifism
/// and Hallowed Fountain; Pacifism goes on seat 1's Bears and the
/// Fountain's payment is open. Seat 2 controls a Forest (card 8).
fn pacifism_then_fountain() -> (Game, [ObjectId; 5]) {
    let prepared = Board::new(
        unrestricted_growth(&[HALLOWED_FOUNTAIN, PACIFISM]),
        "r4-library-witness",
    )
    .step(TurnStep::PrecombatMain)
    .seed(SEED)
    .permanent_or_hand("Rampant Growth", 0, 0, true)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Grizzly Bears", 1, 1, false)
    .library_card("Pacifism", 0)
    .library_card("Hallowed Fountain", 0)
    .library_card("Grizzly Bears", 0)
    .library_card("Forest", 1)
    .permanent_or_hand("Forest", 2, 2, false)
    .empty_libraries()
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let ids = [1, 3, 4, 5, 8].map(|id| Driver::object(&g, id));
    let [_, bears, pacifism, fountain, _] = ids;
    answer(&mut g, 0, Reason::SearchLibrary, &[pacifism, fountain]);
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::EntryAttachment);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: bears }).unwrap(),
    )
    .unwrap();
    let d = next_choice(&mut g);
    assert_eq!(offered_entrant(&d), fountain);
    assert_eq!(
        search_progress(&g.state.rules.frame)["phase"]["phase"],
        "entry"
    );
    (g, ids)
}

/// CR 303.4f-g: a saved host is the exact legal object chosen. A Forest
/// substituted for the Bears never validates; the Bears leaving with its
/// conceding owner does, and Pacifism then stays in the library while the
/// Fountain enters.
#[test]
fn a_saved_aura_host_is_the_chosen_legal_object_or_departed() {
    let (mut g, [forest, _, pacifism, fountain, _]) = pacifism_then_fountain();
    let before = life(&g, 0);
    let swapped = entry_phase(
        vec![pacifism, fountain],
        vec![(pacifism, forest)],
        vec![],
        vec![],
    );
    forged_choice_rejected(&mut g, &swapped, "a Forest substituted for the Bears");
    g.concede(PlayerId(1)).unwrap();
    through_departure(&mut g, 1);
    g.validate_state().unwrap();
    entry_payment(&mut g, true);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 4)),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    let fountain = g.current(Driver::object(&g, 5)).unwrap().clone();
    assert_eq!((fountain.zone, fountain.tapped), (Zone::Battlefield, false));
    assert_eq!(life(&g, 0), minus(before, 2));
    assert_eq!(shuffles(&g, 0), 1);
}

/// CR 303.4f-g, 708.2, 800.4a: reader test for the search caller (edited
/// IR, see [`unrestricted_growth`]). Seat 1 casts Zoetic Cavern face down in
/// its turn; in seat 0's next turn the search finds Pacifism and Hallowed
/// Fountain, Pacifism is answered onto the face-down Cavern, and seat 1
/// concedes while the Fountain's payment is open. The chosen host was legal
/// and the state reads no face of it once it has left: Pacifism stays in
/// the library, the Fountain enters, and seats 2 and 3 play on with their
/// life unchanged.
#[test]
fn a_searched_aura_keeps_a_face_down_host_that_left_with_its_owner() {
    let prepared = Board::new(
        unrestricted_growth(&[HALLOWED_FOUNTAIN, PACIFISM, ZOETIC_CAVERN]),
        "r4-library-witness",
    )
    .step(TurnStep::PrecombatMain)
    .seed(SEED)
    .permanent_or_hand("Rampant Growth", 0, 0, true)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Forest", 0, 0, false)
    .permanent_or_hand("Zoetic Cavern", 1, 1, true)
    .permanent_or_hand("Island", 1, 1, false)
    .permanent_or_hand("Island", 1, 1, false)
    .permanent_or_hand("Island", 1, 1, false)
    .library_card("Forest", 0)
    .library_card("Pacifism", 0)
    .library_card("Hallowed Fountain", 0)
    .library_card("Grizzly Bears", 0)
    .library_card("Forest", 1)
    .library_card("Forest", 2)
    .library_card("Forest", 3)
    .empty_libraries()
    .prepare();
    let mut g = Game::with_trace(prepared, TraceMode::Detailed);
    let main_of = |g: &mut Game, seat: u8| {
        for _ in 0..256 {
            let d = Driver::request(g, u64::MAX);
            if d.reason == Reason::Priority
                && g.state.rules.active == Some(PlayerId(seat))
                && g.state.rules.turn.step == TurnStep::PrecombatMain
                && g.state.rules.stack.is_empty()
            {
                checked(g);
                return;
            }
            let answer = match d.reason {
                Reason::Priority => mtg_witness::temporary::pass(&d),
                Reason::Attackers => d.attack(vec![]),
                Reason::Blockers => d.block(vec![]),
                ref reason => panic!("unexpected decision {reason:?}"),
            };
            g.respond(d.player, d.id, answer).unwrap();
        }
        panic!("seat {seat}'s main phase never came");
    };
    let lives = [2, 3].map(|seat| life(&g, seat));
    main_of(&mut g, 1);
    let card = Driver::object(&g, 3);
    Driver::action(&mut g, Action::CastFaceDown { card });
    Driver::pay(&mut g, &[4, 5, 6]);
    settle(&mut g);
    let cavern = Driver::object(&g, 3);
    assert!(
        g.characteristics(cavern)
            .unwrap()
            .has_type(CardKind::Creature)
    );
    main_of(&mut g, 2);
    main_of(&mut g, 3);
    main_of(&mut g, 0);
    assert_eq!(
        g.zone(Driver::object(&g, 7)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    let [pacifism, fountain] = [8, 9].map(|id| Driver::object(&g, id));
    answer(&mut g, 0, Reason::SearchLibrary, &[pacifism, fountain]);
    let d = next_choice(&mut g);
    assert_eq!(d.reason, Reason::EntryAttachment);
    g.respond(
        d.player,
        d.id,
        d.pick_one(&Candidate::Object { object: cavern }).unwrap(),
    )
    .unwrap();
    let d = next_choice(&mut g);
    assert_eq!(offered_entrant(&d), fountain);
    checked(&g);
    let before = life(&g, 0);
    g.concede(PlayerId(1)).unwrap();
    through_departure(&mut g, 1);
    assert!(g.state.rules.objects.get(&cavern.card).is_none());
    checked(&g);
    assert_recoverable((&g).into());
    entry_payment(&mut g, true);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 8)),
        Some(Zone::Library { owner: PlayerId(0) })
    );
    let fountain = g.current(Driver::object(&g, 9)).unwrap().clone();
    assert_eq!((fountain.zone, fountain.tapped), (Zone::Battlefield, false));
    assert_eq!(life(&g, 0), minus(before, 2));
    for (seat, before) in [2, 3].into_iter().zip(lives) {
        assert!(g.is_live(PlayerId(seat)));
        assert_eq!(life(&g, seat), before);
    }
}

/// CR 800.4a: after the searcher itself concedes, a saved host substituted
/// by seat 2's Forest (still on the battlefield) never validates, while the
/// true Bears does, both while the concession is queued and after the
/// departure. The searcher's own Forest never validates while it is still
/// on the battlefield; once it has left with the searcher, the state reads
/// no face of it (the answer was accepted only from legal hosts), so the
/// substitution is refused by the restore replay instead.
#[test]
fn a_departed_searchers_saved_host_stays_the_chosen_object() {
    let (mut g, [own_forest, _, pacifism, fountain, other_forest]) = pacifism_then_fountain();
    let host = |host: ObjectId| {
        entry_phase(
            vec![pacifism, fountain],
            vec![(pacifism, host)],
            vec![],
            vec![],
        )
    };
    g.concede(PlayerId(0)).unwrap();
    for departed in [false, true] {
        if departed {
            through_departure(&mut g, 0);
            assert!(g.state.rules.objects.get(&own_forest.card).is_none());
        }
        g.validate_state().unwrap();
        forged_choice_rejected(&mut g, &host(other_forest), "a present Forest as host");
        if !departed {
            forged_choice_rejected(
                &mut g,
                &host(own_forest),
                "the searcher's own Forest as host",
            );
            continue;
        }
        let mut forged = g.fork();
        forge_search(&mut forged, |search| search["phase"] = host(own_forest));
        forged.validate_state().unwrap();
        let Err(error) = Game::restore(g.prepared.as_ref().clone(), &forged.snapshot().unwrap())
        else {
            panic!("restored the searcher's departed Forest as host");
        };
        assert!(
            error.contains("snapshot is not reachable from this scenario's accepted inputs"),
            "{error}"
        );
    }
}

/// A search entry never waits without a question: with Zur Murdered and no
/// creature left, and no player departed, an unanswered Pacifism entry is
/// a forged state.
#[test]
fn a_search_entry_without_a_question_never_validates() {
    let mut g = zur(true);
    let pacifism = Driver::object(&g, 5);
    assert_eq!(
        search_progress(&g.state.rules.frame)["phase"]["phase"],
        "pick"
    );
    let pause = entry_phase(vec![pacifism], vec![], vec![], vec![]);
    forged_choice_rejected(&mut g, &pause, "question-less search entry");
}

/// CR 400.3, 401.4: either type is legal, and the card goes to its
/// owner's library even when another player controls it.
#[test]
fn run_aground_puts_either_permanent_type_on_its_owners_library() {
    for card in [3, 4] {
        let prepared = board(&[record!("6ef9bf18-6b09-4398-a502-6867d999ab0c")])
            .permanent_or_hand("Run Aground", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 0, false)
            .permanent_or_hand("Grizzly Bears", 1, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .library_card("Island", 1)
            .empty_libraries()
            .prepare();
        let mut g = Game::with_trace(prepared, TraceMode::Detailed);
        Driver::cast(&mut g, CardId(0));
        let target = Driver::object(&g, card);
        let d = Driver::request(&mut g, u64::MAX);
        assert_eq!(
            d.candidates,
            [3, 4].map(|id| Candidate::Object {
                object: Driver::object(&g, id),
            })
        );
        checked(&g);
        Driver::pick_object(&mut g, target);
        Driver::pay(&mut g, &[1, 2, 5, 6]);
        let mut expected = library(&g, 1);
        expected.insert(0, CardId(card));
        settle(&mut g);
        assert_eq!(library(&g, 1), expected);
        assert_eq!(shuffles(&g, 1), 0);
        assert_recoverable((&g).into());
    }
}

const STOCK_UP: &str = record!("2251e34e-4ce8-4452-9dc6-d8cce8583996");
const DIG_THROUGH_TIME: &str = record!("f8b17b89-26ce-4208-874a-9e1d66514640");
const SLEIGHT_OF_HAND: &str = record!("05a039ad-1689-4d13-b393-6c1219583b5d");
const GLINT_NEST_CRANE: &str = record!("1983478a-cedb-4053-adab-ac5f1a163296");
const COURAGEOUS_OUTRIDER: &str = record!("00915480-ffa8-4930-a158-b1c1f75b7876");
const WANDERING_MIND: &str = record!("0fa886c2-9b58-4368-b2d0-e619c62a554f");
const COMMUNE_WITH_SPIRITS: &str = record!("68f8ed23-024e-414f-bbb2-ab73fbe21b69");
const PICTURES_OF_SPIDER_MAN: &str = record!("4fd74a8c-a4e7-4988-ae02-9a73ab6ec89e");
const ELVISH_REJUVENATOR: &str = record!("71d14755-b81d-4aec-b94d-1637884a5844");

fn inspect_private_prefix(
    game: &mut Game,
    size: usize,
    eligible: usize,
    minimum: u32,
    maximum: u32,
) -> Vec<Observation> {
    let d = next_choice(game);
    assert_eq!((d.player, d.reason), (PlayerId(0), Reason::ChooseInspected));
    let Shape::Pick { slots, .. } = d.shape else {
        panic!("private library selection must be a pick");
    };
    assert_eq!((slots[0].min, slots[0].max), (minimum, maximum));
    assert_eq!(d.candidates.len(), eligible);
    assert_eq!(library_view(game, 0).len(), size);
    // This proves snapshot/journal recovery with quanta 1 and u64::MAX
    // and all four trace modes, including the suspended private choice.
    assert_recoverable((&*game).into());
    (1..4)
        .map(|seat| {
            let o = observation(game, seat);
            assert!(o.decision.is_none());
            assert!(
                o.view
                    .objects
                    .iter()
                    .all(|o| !matches!(o.zone, Zone::Library { .. }))
            );
            assert!(o.view.revealed_library_cards.is_empty());
            o
        })
        .collect()
}

#[test]
fn private_top_selection_takes_multiple_and_bottoms_the_exact_complement() {
    for (name, raw, mana, size) in [
        ("Stock Up", STOCK_UP, 3, 5),
        ("Dig Through Time", DIG_THROUGH_TIME, 8, 7),
    ] {
        let mut worlds = vec![];
        for hidden in ["Forest", "Plains"] {
            let mut setup = board(&[raw]).permanent_or_hand(name, 0, 0, true);
            for _ in 0..mana {
                setup = setup.permanent_or_hand("Island", 0, 0, false);
            }
            for name in std::iter::repeat_n(hidden, size).chain(["Island"]) {
                setup = setup.library_card(name, 0);
            }
            let mut game = Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed);
            Driver::cast(&mut game, CardId(0));
            Driver::pay(&mut game, &(1..=mana).collect::<Vec<_>>());
            let pending = inspect_private_prefix(&mut game, size, size, 2, 2);
            let original = library(&game, 0);
            let selected = objects(&game, &[original[1].0, original[0].0]);
            answer(&mut game, 0, Reason::ChooseInspected, &selected);
            assert_eq!(next_choice(&mut game).reason, Reason::OrderLibraryBottom);
            assert_recoverable((&game).into());
            let bottom = original[2..size].iter().rev().copied().collect::<Vec<_>>();
            let order = objects(&game, &bottom.iter().map(|c| c.0).collect::<Vec<_>>());
            answer(&mut game, 0, Reason::OrderLibraryBottom, &order);
            settle(&mut game);
            assert_eq!(
                library(&game, 0),
                [&original[size..], bottom.as_slice()].concat()
            );
            for card in &original[..2] {
                assert_eq!(
                    game.zone(Driver::object(&game, card.0)),
                    Some(Zone::Hand { owner: PlayerId(0) })
                );
            }
            worlds.push((
                pending,
                (1..4)
                    .map(|seat| observation(&game, seat))
                    .collect::<Vec<_>>(),
            ));
        }
        assert_eq!(worlds[0], worlds[1], "private subset of {name} leaked");
    }
}

#[test]
fn private_top_selection_reveals_only_the_optional_match_before_bottom_ordering() {
    for (name, raw, eligible, lands, commander) in [
        (
            "Glint-Nest Crane",
            GLINT_NEST_CRANE,
            "Sol Ring",
            vec!["Island"; 2],
            false,
        ),
        (
            "Courageous Outrider",
            COURAGEOUS_OUTRIDER,
            "Kamahl, Pit Fighter",
            vec!["Plains"; 4],
            true,
        ),
    ] {
        let mut worlds = vec![];
        for hidden in ["Forest", "Island"] {
            let mut setup = board(&[raw]).permanent_or_hand(name, 0, 0, true);
            for land in &lands {
                setup = setup.permanent_or_hand(land, 0, 0, false);
            }
            for card in [eligible, hidden, hidden, hidden, "Plains"] {
                setup = setup.library_card(card, 0);
            }
            if commander {
                setup = setup.commander(CardId(1 + lands.len() as u32));
            }
            let mut game = Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed);
            Driver::cast(&mut game, CardId(0));
            Driver::pay(&mut game, &(1..=lands.len() as u32).collect::<Vec<_>>());
            let pending = inspect_private_prefix(&mut game, 4, 1, 0, 1);
            let original = library(&game, 0);
            let taken = Driver::object(&game, original[0].0);
            answer(&mut game, 0, Reason::ChooseInspected, &[taken]);
            let identity = identity_in(&game.prepared.catalog, eligible);
            // CR 608.2c: the revealed card goes to the hand before the rest
            // are ordered, so a commander's return is asked first (CR 903.9b).
            if commander {
                let d = next_choice(&mut game);
                assert!(
                    matches!(d.reason, Reason::CommanderReturn { object: Some(named), .. }
                    if named == taken)
                );
                // The revealed card is still on top of the library, shown to
                // every seat (CR 701.20a, 903.9b).
                for seat in 1..4 {
                    let o = observation(&game, seat);
                    let known = o
                        .view
                        .known_library_positions
                        .iter()
                        .map(|p| (p.library_owner, p.position, p.oracle_id.clone()))
                        .collect::<Vec<_>>();
                    assert_eq!(known, [(PlayerId(0), 1, identity.clone())]);
                }
                assert_recoverable((&game).into());
                let response = d
                    .pick_one(&Candidate::Flag {
                        flag: Flag::Destination,
                    })
                    .unwrap();
                game.respond(d.player, d.id, response).unwrap();
            }
            assert_eq!(next_choice(&mut game).reason, Reason::OrderLibraryBottom);
            // The revealed card is in its owner's hand, known to every seat
            // (CR 701.20a); the cards being ordered stay hidden.
            let ordered = (1..4)
                .map(|seat| {
                    let o = observation(&game, seat);
                    assert!(o.view.revealed_library_cards.is_empty());
                    assert_eq!(
                        o.view.known_searched_hand,
                        vec![(PlayerId(0), identity.clone())]
                    );
                    assert!(o.view.known_library_positions.is_empty());
                    o
                })
                .collect::<Vec<_>>();
            assert_recoverable((&game).into());
            let order = objects(&game, &[original[3].0, original[2].0, original[1].0]);
            answer(&mut game, 0, Reason::OrderLibraryBottom, &order);
            settle(&mut game);
            assert_eq!(
                library(&game, 0),
                vec![original[4], original[3], original[2], original[1]]
            );
            let result = (1..4)
                .map(|seat| {
                    let o = observation(&game, seat);
                    assert_eq!(
                        o.view.known_searched_hand,
                        vec![(PlayerId(0), identity.clone())]
                    );
                    o
                })
                .collect::<Vec<_>>();
            worlds.push((pending, ordered, result));
        }
        assert_eq!(worlds[0], worlds[1], "related hidden cards leaked");
    }
}

#[test]
fn private_top_selection_randomizes_remainder_after_taking_or_declining() {
    for (name, raw, eligible, lands, size) in [
        (
            "Wandering Mind",
            WANDERING_MIND,
            "Lightning Bolt",
            vec!["Island", "Mountain", "Island"],
            6,
        ),
        (
            "Commune with Spirits",
            COMMUNE_WITH_SPIRITS,
            "Forest",
            vec!["Forest"],
            4,
        ),
    ] {
        for take in [false, true] {
            let mut worlds = vec![];
            for hidden in ["Grizzly Bears", "Isamaru, Hound of Konda"] {
                let mut setup = board(&[raw]).permanent_or_hand(name, 0, 0, true);
                for land in &lands {
                    setup = setup.permanent_or_hand(land, 0, 0, false);
                }
                for card in std::iter::once(eligible)
                    .chain(std::iter::repeat_n(hidden, size - 1))
                    .chain(["Plains"])
                {
                    setup = setup.library_card(card, 0);
                }
                let mut game =
                    Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed);
                Driver::cast(&mut game, CardId(0));
                Driver::pay(&mut game, &(1..=lands.len() as u32).collect::<Vec<_>>());
                let pending = inspect_private_prefix(&mut game, size, 1, 0, 1);
                let original = library(&game, 0);
                let eligible_card = [Driver::object(&game, original[0].0)];
                answer(
                    &mut game,
                    0,
                    Reason::ChooseInspected,
                    &eligible_card[..usize::from(take)],
                );
                settle(&mut game);
                let after = library(&game, 0);
                assert_eq!(after[0], original[size]);
                let mut bottom = after[1..].to_vec();
                bottom.sort();
                let mut expected = original[usize::from(take)..size].to_vec();
                expected.sort();
                assert_eq!(bottom, expected);
                assert_eq!(shuffles(&game, 0), 0);
                let bottom_memory = game.state.knowledge.visibility[0]
                    .own_knowledge
                    .iter()
                    .filter(|action| {
                        matches!(
                            action,
                            OwnKnowledgeAction::LibrarySelected { .. }
                                | OwnKnowledgeAction::LibraryBottomRandomized { .. }
                        )
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                assert_eq!(
                    bottom_memory,
                    [OwnKnowledgeAction::LibraryBottomRandomized {
                        count: size - usize::from(take)
                    }],
                );
                let result = (1..4)
                    .map(|seat| {
                        let o = observation(&game, seat);
                        assert_eq!(o.view.known_searched_hand.len(), usize::from(take));
                        o
                    })
                    .collect::<Vec<_>>();
                worlds.push((pending, result));
            }
            assert_eq!(worlds[0], worlds[1], "randomized hidden cards leaked");
        }
    }
}

const STRATEGIC_PLANNING: &str = record!("02b5acf3-47cb-4d39-9307-e02656f1879b");

/// CR 608.2c-d, 110.2a, 401.4: Elvish Rejuvenator puts the land it chose
/// onto the battlefield tapped under its controller's control and the rest
/// on the bottom in one random placement, with no order question.
#[test]
fn private_top_selection_puts_a_chosen_land_onto_the_battlefield_tapped() {
    let mut setup =
        board(&[ELVISH_REJUVENATOR]).permanent_or_hand("Elvish Rejuvenator", 0, 0, true);
    for _ in 0..3 {
        setup = setup.permanent_or_hand("Forest", 0, 0, false);
    }
    for card in [
        "Grizzly Bears",
        "Plains",
        "Lightning Bolt",
        "Island",
        "Sol Ring",
        "Forest",
    ] {
        setup = setup.library_card(card, 0);
    }
    let mut game = Game::with_trace(setup.empty_libraries().prepare(), TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3]);
    let original = library(&game, 0);
    inspect_private_prefix(&mut game, 5, 2, 0, 1);
    let plains = Driver::object(&game, original[1].0);
    answer(&mut game, 0, Reason::ChooseInspected, &[plains]);
    settle(&mut game);
    let entered = game.current(Driver::object(&game, original[1].0)).unwrap();
    assert_eq!(entered.zone, Zone::Battlefield);
    assert!(entered.tapped);
    assert_eq!(entered.controller, PlayerId(0));
    let after = library(&game, 0);
    assert_eq!(after[0], original[5]);
    let mut rest = after[1..].to_vec();
    rest.sort();
    let mut expected = [original[0], original[2], original[3], original[4]].to_vec();
    expected.sort();
    assert_eq!(rest, expected);
    assert_eq!(shuffles(&game, 0), 0);
}

/// CR 608.2c-d: Strategic Planning puts the card it chose into its hand
/// and the rest into its graveyard.
#[test]
fn private_top_selection_puts_the_rest_into_the_graveyard() {
    let prepared = board(&[STRATEGIC_PLANNING])
        .permanent_or_hand("Strategic Planning", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Grizzly Bears", 0)
        .library_card("Island", 0)
        .library_card("Lightning Bolt", 0)
        .library_card("Forest", 0)
        .empty_libraries()
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2]);
    let original = library(&game, 0);
    inspect_private_prefix(&mut game, 3, 3, 1, 1);
    let island = Driver::object(&game, original[1].0);
    answer(&mut game, 0, Reason::ChooseInspected, &[island]);
    settle(&mut game);
    assert_eq!(
        game.zone(Driver::object(&game, original[1].0)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    for card in [original[0], original[2]] {
        assert_eq!(
            game.zone(Driver::object(&game, card.0)),
            Some(Zone::Graveyard { owner: PlayerId(0) })
        );
    }
    assert_eq!(library(&game, 0), [original[3]]);
}

/// Pictures of Spider-Man's "reveal up to two creature cards from among
/// them" refines the looked-at group through a reference the block account
/// cannot resolve to one antecedent, so the card rejects whole.
#[test]
fn private_top_selection_up_to_two_rejects_its_refined_group() {
    crate::account_rejects(PICTURES_OF_SPIDER_MAN, "account:ref:ambiguous");
}

#[test]
fn private_top_selection_places_a_single_other_card_without_an_order_prompt() {
    let prepared = board(&[SLEIGHT_OF_HAND])
        .permanent_or_hand("Sleight of Hand", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Grizzly Bears", 0)
        .library_card("Forest", 0)
        .library_card("Plains", 0)
        .empty_libraries()
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    let original = library(&game, 0);
    let taken = Driver::object(&game, original[0].0);
    answer(&mut game, 0, Reason::ChooseInspected, &[taken]);
    settle(&mut game);
    assert_eq!(library(&game, 0), vec![original[2], original[1]]);
}

#[test]
fn private_top_selection_decline_invalidates_the_old_opening_bottom_suffix() {
    let mut setup = board(&[COMMUNE_WITH_SPIRITS])
        .permanent_or_hand("Commune with Spirits", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false);
    for _ in 0..92 {
        setup = setup.library_card("Forest", 0);
    }
    let mut game = Game::with_trace(
        setup
            .library_card("Mountain", 0)
            .empty_libraries()
            .prepare(),
        TraceMode::Detailed,
    );
    let original = library(&game, 0);
    let old_bottom = RememberedCard {
        memory_ref: "opening-bottom-0".into(),
        oracle_id: identity("Mountain"),
    };
    // Feed the same reducer used by search capture an opening memory with
    // the actual prior bottom card. Before the spell, its count and order
    // proof is valid. Declining keeps that count valid and changes the suffix.
    let mut history = vec![OwnKnowledgeAction::OpeningBottom {
        cards: vec![old_bottom.clone()],
    }];
    assert_eq!(
        known_suffix(&history, original.len()).unwrap(),
        [old_bottom]
    );

    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1]);
    answer(&mut game, 0, Reason::ChooseInspected, &[]);
    settle(&mut game);

    let after = library(&game, 0);
    assert_eq!(after.len(), original.len());
    assert_eq!(after[after.len() - 5], *original.last().unwrap());
    history.extend(
        game.state.knowledge.visibility[0]
            .own_knowledge
            .iter()
            .cloned(),
    );
    assert!(history.contains(&OwnKnowledgeAction::LibraryBottomRandomized { count: 4 }));
    assert!(matches!(
        known_suffix(&history, after.len()),
        Err(SearchRejection::UnsupportedHistory(_))
    ));
}

#[test]
fn private_top_selection_resumes_the_second_commander_replacement() {
    // The private board exercises two designations without using production
    // deck admission. The selected spell's text comes from the frozen archive.
    let prepared = board(&[STOCK_UP])
        .permanent_or_hand("Stock Up", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Island", 0, 0, false)
        .library_card("Isamaru, Hound of Konda", 0)
        .library_card("Kamahl, Pit Fighter", 0)
        .library_card("Forest", 0)
        .library_card("Mountain", 0)
        .library_card("Plains", 0)
        .library_card("Island", 0)
        .commander(CardId(4))
        .commander(CardId(5))
        .empty_libraries()
        .prepare();
    let mut game = Game::with_trace(prepared, TraceMode::Detailed);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[1, 2, 3]);
    let original = library(&game, 0);
    let selected = objects(&game, &[4, 5]);
    answer(&mut game, 0, Reason::ChooseInspected, &selected);

    // CR 608.2c, 903.9b: the chosen cards go to the hand, each commander's
    // return asked in turn, before the rest are ordered.
    for (object, flag) in selected
        .into_iter()
        .zip([Flag::CommandZone, Flag::Destination])
    {
        let d = next_choice(&mut game);
        assert!(matches!(
            d.reason,
            Reason::CommanderReturn { object: Some(named), destination: Zone::Hand { owner: PlayerId(0) }, .. }
                if named == object
        ));
        assert_recoverable((&game).into());
        let response = d.pick_one(&Candidate::Flag { flag }).unwrap();
        game.respond(d.player, d.id, response).unwrap();
    }
    let bottom = objects(&game, &[8, 7, 6]);
    answer(&mut game, 0, Reason::OrderLibraryBottom, &bottom);
    settle(&mut game);

    assert_eq!(
        game.zone(Driver::object(&game, 4)),
        Some(Zone::Command { owner: PlayerId(0) })
    );
    assert_eq!(
        game.zone(Driver::object(&game, 5)),
        Some(Zone::Hand { owner: PlayerId(0) })
    );
    assert_eq!(
        library(&game, 0),
        vec![original[5], CardId(8), CardId(7), CardId(6)]
    );
}
